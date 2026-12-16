//! Secret values that must never reach a log line, a banner or a `Debug` print.

/// A Harvest API token.
///
/// `Debug` and `Display` print `<redacted>`, so every type that holds or
/// passes a token can derive `Debug`. [`ApiToken::expose`] is the only way
/// to read the text.
#[derive(Clone, Default)]
pub struct ApiToken(String);

impl ApiToken {
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    /// The token text. Call it only where the token is used: the HTTP header,
    /// the credential store, the input field.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for ApiToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

impl std::fmt::Display for ApiToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_and_display_redact_the_token() {
        let token = ApiToken::new("tok-7f3a9c");
        assert_eq!(format!("{token:?}"), "<redacted>");
        assert_eq!(format!("{token}"), "<redacted>");
        assert_eq!(token.expose(), "tok-7f3a9c");
    }
}
