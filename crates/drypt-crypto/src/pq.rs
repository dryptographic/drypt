//! ML-KEM-768 (FIPS 203) and ML-DSA-65 (FIPS 204).
//!
//! Keys are handled as seeds wherever the standard allows it: a 64-byte seed
//! reconstructs an ML-KEM decapsulation key and a 32-byte seed reconstructs an
//! ML-DSA signing key, so wallets store seeds, not expanded keys.

use drypt_note::{Kem, KemError};
use getrandom::SysRng;
use ml_dsa::{
    EncodedSignature, EncodedVerifyingKey, Keypair, MlDsa65, Signature, SigningKey, VerifyingKey,
};
use ml_kem::{
    Decapsulate, Encapsulate, Key, KeyExport, Seed,
    ml_kem_768::{Ciphertext, DecapsulationKey, EncapsulationKey},
};
use rand_core::UnwrapErr;
use zeroize::Zeroizing;

/// ML-KEM-768 encapsulation key length.
pub const KEM_PUBLIC_KEY_LEN: usize = 1184;
/// ML-KEM-768 ciphertext length.
pub const KEM_CIPHERTEXT_LEN: usize = 1088;
/// ML-KEM-768 decapsulation seed length.
pub const KEM_SEED_LEN: usize = 64;

/// ML-DSA-65 verifying key length.
pub const DSA_VERIFYING_KEY_LEN: usize = 1952;
/// ML-DSA-65 signature length.
pub const DSA_SIGNATURE_LEN: usize = 3309;
/// ML-DSA-65 signing seed length.
pub const DSA_SEED_LEN: usize = 32;

/// ML-DSA context string: every drypt signature is bound to this protocol,
/// so it cannot be replayed in another system that also uses ML-DSA.
pub const DSA_CONTEXT: &[u8] = b"drypt/mldsa/v0";

/// A KEM keypair: the seed that reconstructs the secret key, plus the public key.
///
/// Deliberately not `Clone`: duplicating a secret seed would multiply the
/// copies that have to be zeroized. Derive a fresh keypair from the seed with
/// [`kem_keypair`] instead.
pub struct KemKeypair {
    pub seed: Zeroizing<[u8; KEM_SEED_LEN]>,
    pub public_key: Vec<u8>,
}

impl core::fmt::Debug for KemKeypair {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("KemKeypair")
            .field("public_key_len", &self.public_key.len())
            .finish_non_exhaustive()
    }
}

/// Derive an ML-KEM-768 keypair from a 64-byte seed.
pub fn kem_keypair(seed: &[u8; KEM_SEED_LEN]) -> KemKeypair {
    let seed_array = Seed::try_from(&seed[..]).expect("64-byte ML-KEM seed");
    let decapsulation = DecapsulationKey::from_seed(seed_array);
    KemKeypair {
        seed: Zeroizing::new(*seed),
        public_key: decapsulation.encapsulation_key().to_bytes().to_vec(),
    }
}

/// ML-KEM-768 as the note protocol's [`Kem`].
#[derive(Clone, Copy, Debug, Default)]
pub struct MlKem768Kem;

impl Kem for MlKem768Kem {
    fn public_key_len(&self) -> usize {
        KEM_PUBLIC_KEY_LEN
    }

    fn ciphertext_len(&self) -> usize {
        KEM_CIPHERTEXT_LEN
    }

    fn encapsulate(&self, public_key: &[u8]) -> Result<(Vec<u8>, Zeroizing<Vec<u8>>), KemError> {
        let key = Key::<EncapsulationKey>::try_from(public_key)
            .map_err(|_| KemError::InvalidPublicKey)?;
        let encapsulation = EncapsulationKey::new(&key).map_err(|_| KemError::InvalidPublicKey)?;
        let mut rng = UnwrapErr(SysRng);
        let (ciphertext, shared) = encapsulation.encapsulate_with_rng(&mut rng);
        Ok((ciphertext.to_vec(), Zeroizing::new(shared.to_vec())))
    }

    fn decapsulate(
        &self,
        secret_key: &[u8],
        ciphertext: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, KemError> {
        let seed = Seed::try_from(secret_key).map_err(|_| KemError::InvalidSecretKey)?;
        let ciphertext =
            Ciphertext::try_from(ciphertext).map_err(|_| KemError::InvalidCiphertext)?;
        let decapsulation = DecapsulationKey::from_seed(seed);
        Ok(Zeroizing::new(
            decapsulation.decapsulate(&ciphertext).to_vec(),
        ))
    }
}

fn signing_key(seed: &[u8; DSA_SEED_LEN]) -> SigningKey<MlDsa65> {
    let seed = ml_dsa::Seed::try_from(&seed[..]).expect("32-byte ML-DSA seed");
    SigningKey::from_seed(&seed)
}

/// The ML-DSA-65 verifying key for a signing seed.
pub fn dsa_verifying_key(seed: &[u8; DSA_SEED_LEN]) -> Vec<u8> {
    signing_key(seed).verifying_key().encode().to_vec()
}

/// Sign `message` with ML-DSA-65 under the drypt context string.
/// Deterministic: the same key and message always produce the same signature.
pub fn dsa_sign(seed: &[u8; DSA_SEED_LEN], message: &[u8]) -> Vec<u8> {
    signing_key(seed)
        .expanded_key()
        .sign_deterministic(message, DSA_CONTEXT)
        .expect("ML-DSA rejection sampling finds a signature")
        .encode()
        .to_vec()
}

/// Verify an ML-DSA-65 signature made under the drypt context string.
/// Malformed inputs are simply `false`.
pub fn dsa_verify(verifying_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let Ok(encoded_key) = EncodedVerifyingKey::<MlDsa65>::try_from(verifying_key) else {
        return false;
    };
    let Ok(encoded_signature) = EncodedSignature::<MlDsa65>::try_from(signature) else {
        return false;
    };
    let key = VerifyingKey::<MlDsa65>::decode(&encoded_key);
    let Some(signature) = Signature::<MlDsa65>::decode(&encoded_signature) else {
        return false;
    };
    key.verify_with_context(message, DSA_CONTEXT, &signature)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ml_kem_768_roundtrip() {
        let keypair = kem_keypair(&[1u8; KEM_SEED_LEN]);
        assert_eq!(keypair.public_key.len(), KEM_PUBLIC_KEY_LEN);
        let kem = MlKem768Kem;
        let (ciphertext, shared) = kem.encapsulate(&keypair.public_key).expect("encapsulate");
        assert_eq!(ciphertext.len(), KEM_CIPHERTEXT_LEN);
        let recovered = kem
            .decapsulate(&keypair.seed[..], &ciphertext)
            .expect("decapsulate");
        assert_eq!(*shared, *recovered);
    }

    #[test]
    fn ml_kem_rejects_malformed_inputs() {
        let kem = MlKem768Kem;
        assert_eq!(
            kem.encapsulate(&[0u8; 3]).unwrap_err(),
            KemError::InvalidPublicKey
        );
        assert_eq!(
            kem.decapsulate(&[0u8; 3], &[0u8; KEM_CIPHERTEXT_LEN])
                .unwrap_err(),
            KemError::InvalidSecretKey
        );
    }

    #[test]
    fn ml_dsa_65_sign_verify() {
        let seed = [3u8; DSA_SEED_LEN];
        let verifying_key = dsa_verifying_key(&seed);
        assert_eq!(verifying_key.len(), DSA_VERIFYING_KEY_LEN);

        let signature = dsa_sign(&seed, b"drypt");
        assert_eq!(signature.len(), DSA_SIGNATURE_LEN);
        assert!(dsa_verify(&verifying_key, b"drypt", &signature));

        assert!(!dsa_verify(&verifying_key, b"drypt!", &signature));
        assert!(!dsa_verify(
            &verifying_key,
            b"drypt",
            &signature[..signature.len() - 1]
        ));
        assert!(!dsa_verify(&verifying_key[..10], b"drypt", &signature));
    }

    #[test]
    fn signatures_are_deterministic() {
        let seed = [3u8; DSA_SEED_LEN];
        assert_eq!(dsa_sign(&seed, b"drypt"), dsa_sign(&seed, b"drypt"));
        assert_ne!(dsa_sign(&seed, b"drypt"), dsa_sign(&seed, b"drypt!"));
    }
}
