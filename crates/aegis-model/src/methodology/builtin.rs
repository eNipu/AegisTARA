//! Every pack this build carries, found by key or by a project's pin.

use super::Methodology;
use crate::store::MethodologyPin;

/// Former versions of the built-in packs. A project pins the exact pack it
/// was made with, so a pack that was ever released stays readable here.
/// Files under `packs/retired/` are never edited.
const RETIRED: [&[u8]; 2] = [
    include_bytes!("../../packs/retired/eu-cra-0.1.0.json"),
    include_bytes!("../../packs/retired/stride-services-cloud-0.1.0.json"),
];

impl Methodology {
    /// The packs offered for new projects, in the order they are shown.
    /// Time O(1).
    #[must_use]
    pub fn builtin_packs() -> [&'static [u8]; 3] {
        [
            Self::iso21434_r155_pack().as_bytes(),
            Self::eu_cra_pack(),
            Self::stride_services_cloud_pack(),
        ]
    }

    /// Former versions of built-in packs, kept only so that projects made
    /// with them still open. Time O(1).
    #[must_use]
    pub const fn retired_packs() -> [&'static [u8]; 2] {
        RETIRED
    }

    /// The methodologies offered for new projects, in the order they are
    /// shown. Time O(total pack bytes).
    pub fn builtins() -> impl Iterator<Item = Self> {
        Self::builtin_packs()
            .into_iter()
            .filter_map(|pack| Self::read_pack(pack).ok())
    }

    /// The built-in methodology `pin` names: by digest when it has one, else
    /// by key and version. `None` if this build does not carry it.
    /// Time O(total pack bytes).
    ///
    /// ```
    /// use aegis_model::{Methodology, MethodologyPin};
    ///
    /// let m = Methodology::eu_cra().unwrap();
    /// let pin = MethodologyPin::Pinned {
    ///     key: m.key().into(),
    ///     version: m.version().into(),
    ///     digest: m.pack_digest().into(),
    /// };
    /// assert_eq!(Methodology::builtin_for(&pin), Some(m));
    /// ```
    #[must_use]
    pub fn builtin_for(pin: &MethodologyPin) -> Option<Self> {
        Self::builtins()
            .chain(
                RETIRED
                    .into_iter()
                    .filter_map(|pack| Self::read_pack(pack).ok()),
            )
            .find(|m| m.matches_pin(pin))
    }

    /// Whether `pin` names this methodology: the same digest, or for a file
    /// without one the same key and version. Time O(1).
    #[must_use]
    pub fn matches_pin(&self, pin: &MethodologyPin) -> bool {
        match pin {
            MethodologyPin::Pinned { digest, .. } => self.pack_digest() == digest,
            MethodologyPin::LegacyUnpinned { key, version } => {
                self.key() == key && self.version() == version
            }
        }
    }
}
