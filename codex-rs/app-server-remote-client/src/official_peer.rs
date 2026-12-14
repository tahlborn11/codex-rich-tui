//! macOS validation for the process at the other end of a local daemon socket.

use std::io::Error;
use std::io::ErrorKind;
use std::io::Result as IoResult;

use codex_uds::UnixStream;
use core_foundation::base::TCFType;
use core_foundation::data::CFData;
use security_framework::os::macos::code_signing::Flags;
use security_framework::os::macos::code_signing::GuestAttributes;
use security_framework::os::macos::code_signing::SecCode;
use security_framework::os::macos::code_signing::SecRequirement;

const OPENAI_CODE_REQUIREMENT: &str = "identifier \"codex\" and anchor apple generic and certificate leaf[subject.OU] = \"2DC432GLL2\"";

/// Official package whose wire contracts have been checked against this frontend.
pub const SUPPORTED_OFFICIAL_BACKEND_VERSION: &str = "0.178.0-alpha.5";

/// Accept only the official build validated for this frontend's upstream baseline.
pub fn is_supported_official_backend_version(version: &str) -> bool {
    version == SUPPORTED_OFFICIAL_BACKEND_VERSION
        && env!("CARGO_PKG_VERSION").split(['-', '+']).next() == Some("0.178.0")
}

pub(super) fn verify_server_version(version: Option<&str>) -> IoResult<()> {
    if !version.is_some_and(is_supported_official_backend_version) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!(
                "official backend version {:?} is incompatible with Rich's upstream version {}; use the validated official backend {}",
                version,
                env!("CARGO_PKG_VERSION"),
                SUPPORTED_OFFICIAL_BACKEND_VERSION,
            ),
        ));
    }
    Ok(())
}

/// Validates the actual process bound to `stream`, not the executable selected
/// to launch it. This intentionally performs no Keychain or authentication
/// operation.
pub(super) fn verify_openai_signed_peer(stream: &UnixStream) -> IoResult<()> {
    let audit_token = stream.peer_audit_token().map_err(|err| {
        Error::new(
            ErrorKind::PermissionDenied,
            format!(
                "official OpenAI-signed backend is required: unable to inspect socket peer: {err}"
            ),
        )
    })?;
    let audit_token_data = CFData::from_buffer(&audit_token);
    let mut attributes = GuestAttributes::new();
    attributes.set_audit_token(audit_token_data.as_concrete_TypeRef());

    let code = SecCode::copy_guest_with_attribues(None, &attributes, Flags::NONE).map_err(|err| {
        Error::new(
            ErrorKind::PermissionDenied,
            format!("official OpenAI-signed backend is required: unable to identify socket peer: {err}"),
        )
    })?;
    let requirement = OPENAI_CODE_REQUIREMENT
        .parse::<SecRequirement>()
        .map_err(|err| {
            Error::new(
                ErrorKind::PermissionDenied,
                format!(
                    "official OpenAI-signed backend is required: invalid signing requirement: {err}"
                ),
            )
        })?;
    code.check_validity(
        Flags::STRICT_VALIDATE | Flags::NO_NETWORK_ACCESS,
        &requirement,
    )
    .map_err(|err| {
        Error::new(
            ErrorKind::PermissionDenied,
            format!("official OpenAI-signed backend is required: socket peer failed signing validation: {err}"),
        )
    })
}

#[cfg(test)]
mod version_tests {
    use super::*;

    #[test]
    fn official_connection_requires_the_validated_backend_build() {
        assert!(verify_server_version(Some("0.178.0-alpha.5")).is_ok());
        assert!(verify_server_version(None).is_err());
        for version in [
            "0.164.0",
            "0.169.0",
            "0.172.0",
            "0.176.0-alpha.35",
            "0.178.0-alpha.1",
            "0.178.0-alpha.5.1",
            "0.178.0-alpha.7",
            "0.178.0-alpha.10",
            "0.174.0-alpha.9",
            "0.178.0-alpha.36",
            "0.178.0",
            "0.174.9",
            "0.174.invalid",
            "0.178.0-alpha.5+rich",
        ] {
            assert!(verify_server_version(Some(version)).is_err(), "{version}");
        }
    }
}
