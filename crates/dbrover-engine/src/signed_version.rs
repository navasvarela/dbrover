//! Which version of DbRover an update package was signed as.
//!
//! The update manifest isn't signed, so the version it gives a package is only its word. The
//! release workflow signs each package with a comment that has the package's file name, and so
//! its version (`packaging/signing/sign-updates.sh`).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::Signature;

/// Why an update's signature doesn't vouch for the version offered.
#[derive(Debug, thiserror::Error)]
pub enum SignedVersionError {
    #[error("the update's signature isn't base64")]
    Encoding(#[from] base64::DecodeError),
    #[error("the update's signature isn't text")]
    Text(#[from] std::string::FromUtf8Error),
    #[error("the update's signature isn't in minisign's format")]
    Format(#[from] minisign_verify::Error),
    #[error("the update's signature doesn't name its package")]
    Unnamed,
    #[error("the update is offered as DbRover {offered}, but its package was signed as {signed}")]
    OtherVersion { offered: String, signed: String },
}

/// Checks that `signature`, as the manifest has it, names a package of `version`.
///
/// This only reads the signature. The updater verifies it, comment included, once it has the
/// package, and installs nothing before that.
pub(crate) fn check(signature: &str, version: &str) -> Result<(), SignedVersionError> {
    let signed = signed_file(signature)?;
    // Every copy already installed looks for the version between two hyphens, so the packages'
    // names must keep it there. The rest of the name may change.
    if signed.contains(&format!("-{version}-")) {
        Ok(())
    } else {
        Err(SignedVersionError::OtherVersion {
            offered: version.to_owned(),
            signed,
        })
    }
}

/// The file name in the signature's comment, whose fields are separated by tabs:
/// `timestamp:1798629705⇥file:dbrover-1.2.3-x86_64.AppImage`.
fn signed_file(signature: &str) -> Result<String, SignedVersionError> {
    let signature = Signature::decode(&String::from_utf8(STANDARD.decode(signature)?)?)?;
    signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("file:"))
        .map(str::to_owned)
        .ok_or(SignedVersionError::Unnamed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A signature with this comment. Its other lines have the right form and sign nothing.
    fn signature(comment: &str) -> String {
        let key_and_signature = STANDARD.encode([b"ED".as_slice(), &[0; 72]].concat());
        let comment_signature = STANDARD.encode([0; 64]);
        STANDARD.encode(format!(
            "untrusted comment: a test\n{key_and_signature}\n\
             trusted comment: {comment}\n{comment_signature}\n"
        ))
    }

    #[test]
    fn takes_every_package_of_the_version() {
        for file in [
            "dbrover-0.47.0-macos-universal.app.tar.gz",
            "dbrover-0.47.0-x86_64.AppImage",
            "dbrover-0.47.0-windows-x64-setup.exe",
        ] {
            let signature = signature(&format!("timestamp:1798629705\tfile:{file}"));
            assert!(check(&signature, "0.47.0").is_ok(), "{file}");
        }
    }

    #[test]
    fn refuses_a_package_of_another_version() {
        let signature = signature("timestamp:1798629705\tfile:dbrover-0.46.1-x86_64.AppImage");
        for offered in ["0.47.0", "0.46.10", "0.46", "10.46.1", ""] {
            let refused = check(&signature, offered);
            assert!(
                matches!(refused, Err(SignedVersionError::OtherVersion { .. })),
                "offered as {offered:?}: {refused:?}"
            );
        }
    }

    #[test]
    fn refuses_a_signature_that_names_no_version() {
        // What cargo-packager signed on macOS up to 0.46.
        let bundle = signature("timestamp:1798629705\tfile:DbRover.app.tar.gz");
        assert!(matches!(
            check(&bundle, "0.47.0"),
            Err(SignedVersionError::OtherVersion { .. })
        ));
        let unnamed = signature("-0.47.0-");
        assert!(matches!(
            check(&unnamed, "0.47.0"),
            Err(SignedVersionError::Unnamed)
        ));
    }

    #[test]
    fn refuses_what_is_not_a_signature() {
        for (text, reason) in [
            ("not base64!", "isn't base64"),
            (&STANDARD.encode([0xff, 0xfe]), "isn't text"),
            (&STANDARD.encode("-0.47.0-"), "minisign's format"),
        ] {
            let refused = check(text, "0.47.0").unwrap_err().to_string();
            assert!(refused.contains(reason), "{refused}");
        }
    }
}
