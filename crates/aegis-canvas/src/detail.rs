//! Card content and zoom policy for detail scenes.

use crate::geometry::Size;
use crate::scene::LayoutConfig;

/// Content shown on a card, in increasing order of detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetailLevel {
    /// Node identity and status.
    Compact,
    /// Identity, status, and factor cells.
    Factors,
    /// Factors plus initial and residual feasibility and risk.
    Full,
}

/// Whether card content follows the viewport zoom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DetailMode {
    /// Select content based on zoom.
    #[default]
    Auto,
    /// Keep a fixed level at any zoom.
    Pinned(DetailLevel),
}

impl DetailMode {
    /// Resolves the card content, switching at zooms 0.8 and 1.2.
    #[must_use]
    pub fn resolve(self, zoom: f32) -> DetailLevel {
        match self {
            Self::Pinned(level) => level,
            Self::Auto if zoom >= 1.2 => DetailLevel::Full,
            Self::Auto if zoom >= 0.8 => DetailLevel::Factors,
            Self::Auto => DetailLevel::Compact,
        }
    }
}

/// Display-ready text supplied by the caller for a detail card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodeDetail {
    /// Factor cells, in reading order.
    pub factors: Vec<String>,
    /// Initial and residual feasibility rows.
    pub feasibility: Option<[String; 2]>,
    /// Initial and residual risk rows.
    pub risks: Option<[String; 2]>,
}

pub(crate) const FACTOR_ROW_HEIGHT: f32 = 18.0;

/// Sizes every card for the maximum factor count in the scene.
#[must_use]
pub fn detail_layout(factor_count: usize) -> LayoutConfig {
    LayoutConfig {
        node: Size::new(
            420.0,
            128.0 + FACTOR_ROW_HEIGHT * factor_count.div_ceil(2) as f32,
        ),
        ..LayoutConfig::default()
    }
}
