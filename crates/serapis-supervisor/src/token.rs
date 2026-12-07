//! The session token.
//!
//! `control-api.md` defines the token as the session secret, so it must come from a CSPRNG.
//! `getrandom` uses the OS random source (`RtlGenRandom` on Windows, `getrandom(2)` on Linux).
//! There is no clock or `/dev/urandom` fallback: a weak token is worse than a clear error.

#[derive(Debug, thiserror::Error)]
#[error("cannot read the system random source: {0}")]
pub struct TokenError(String);

/// Mint the session token from the OS CSPRNG.
pub fn mint() -> Result<u64, TokenError> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|error| TokenError(error.to_string()))?;
    Ok(u64::from_le_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_tokens_differ() {
        // A repeat would be a broken RNG; exact equality of two independent draws is a
        // 2^-64 event, so this is a safe smoke test.
        assert_ne!(mint().unwrap(), mint().unwrap());
    }
}
