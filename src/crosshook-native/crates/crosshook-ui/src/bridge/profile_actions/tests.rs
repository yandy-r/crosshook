//! Name validation without I/O.

use super::*;

#[test]
fn names_the_store_refuses_get_the_invalid_name_message() {
    for bad in [
        "", "  ", ".", "..", "a/b", "a\\b", "a:b", "a<b", "a|b", "a?b", "a*b", "a\"b",
    ] {
        assert_eq!(
            validate_profile_name(bad),
            Err(INVALID_NAME.to_owned()),
            "{bad:?}"
        );
    }
    assert_eq!(
        validate_profile_name("  Elden Ring "),
        Ok("Elden Ring".to_owned())
    );
}
