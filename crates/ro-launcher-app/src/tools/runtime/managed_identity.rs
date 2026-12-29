use std::collections::BTreeSet;

use crate::tools::artifacts::ArtifactArchitecture;
use crate::tools::artifacts::{
    catalog_descriptor, decode_hex_digest, expected_digest_hex, ExpectedDigest,
};
use crate::tools::runners::{managed_dxvk_source_digest_bytes, MANAGED_DXVK_ID};
#[cfg(test)]
use crate::tools::runners::{managed_runtime_ready, MANAGED_RUNNER_ID};

#[cfg(test)]
use super::model::PayloadVerification;
use super::model::{
    ArtifactId, ArtifactIdentity, DigestAlgorithm, SourceDigest, ARTIFACT_IDENTITY_SCHEMA_VERSION,
};

#[cfg(test)]
pub(crate) fn managed_runtime_payload_verification() -> PayloadVerification {
    if managed_runtime_ready() {
        PayloadVerification::ShapeVerified
    } else {
        PayloadVerification::Unverified
    }
}

#[cfg(test)]
pub(crate) fn managed_proton_artifact_identity() -> ArtifactIdentity {
    managed_proton_artifact_identity_for_id(MANAGED_RUNNER_ID)
}

pub(crate) fn managed_proton_artifact_identity_for_id(id: &str) -> ArtifactIdentity {
    let descriptor = catalog_descriptor(id).expect("known managed Proton descriptor");
    ArtifactIdentity {
        schema_version: ARTIFACT_IDENTITY_SCHEMA_VERSION,
        artifact_id: ArtifactId::new(descriptor.id).expect("managed runner id"),
        source_digest: SourceDigest {
            algorithm: match descriptor.digest {
                ExpectedDigest::Sha256(_) => DigestAlgorithm::Sha256,
                ExpectedDigest::Sha512(_) => DigestAlgorithm::Sha512,
            },
            bytes: decode_hex_digest(expected_digest_hex(descriptor.digest)),
        },
        platform: descriptor.platform.to_string(),
        architectures: descriptor.architectures.iter().copied().collect(),
        install_recipe_revision: descriptor.recipe_revision,
    }
}

pub(crate) fn managed_dxvk_artifact_identity() -> ArtifactIdentity {
    ArtifactIdentity {
        schema_version: ARTIFACT_IDENTITY_SCHEMA_VERSION,
        artifact_id: ArtifactId::new(MANAGED_DXVK_ID).expect("managed dxvk id"),
        source_digest: SourceDigest {
            algorithm: DigestAlgorithm::Sha256,
            bytes: managed_dxvk_source_digest_bytes(),
        },
        platform: "linux-x86_64".to_string(),
        architectures: BTreeSet::from([ArtifactArchitecture::X86, ArtifactArchitecture::X86_64]),
        install_recipe_revision: 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_identity_still_shape_verified_not_source_and_payload() {
        assert_ne!(
            PayloadVerification::ShapeVerified,
            PayloadVerification::SourceAndPayloadVerified
        );
        if managed_runtime_ready() {
            assert_eq!(
                managed_runtime_payload_verification(),
                PayloadVerification::ShapeVerified
            );
        } else {
            assert_eq!(
                managed_runtime_payload_verification(),
                PayloadVerification::Unverified
            );
        }
    }
}
