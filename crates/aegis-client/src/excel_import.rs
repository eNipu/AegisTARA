//! State of the Excel import screen (job 231, INT-02).
//!
//! Holds the chosen file's bytes and parsed workbook, the chosen sheet and
//! column mapping, and a dry-run preview that is recomputed after every
//! change. The screen in the shell only draws this state; the rules live
//! here so they are tested without a window. The importer itself is
//! [`crate::excel`].

use std::io::{self, Read as _};
use std::path::Path;

use aegis_model::{ElementNamesDef, Op, Project};

use crate::excel::{
    ExcelError, ExcelMapping, ExcelPreview, MAX_XLSX_BYTES, WorkbookData, preview_import,
    read_workbook,
};
use crate::i18n::Catalog;
use crate::phrase::Phrase;

/// One importable column of a TARA worksheet, matching one column field of
/// [`ExcelMapping`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExcelField {
    /// Component name.
    Component,
    /// System name of the row's component.
    System,
    /// Asset name.
    Asset,
    /// Comma-separated security properties.
    Properties,
    /// Damage scenario name.
    Damage,
    /// Impact rating.
    Impact,
    /// Threat scenario name.
    Threat,
    /// Threat category label.
    Category,
    /// Direct feasibility or likelihood label.
    Feasibility,
    /// Treatment decision.
    Treatment,
    /// Security control name.
    Control,
    /// Cybersecurity goal name.
    Goal,
    /// Cybersecurity claim statement.
    Claim,
    /// Whether the threat scales.
    Scales,
    /// Reasoning behind the scaling rating.
    ScalingReason,
    /// Responsible parties.
    Responsible,
}

impl ExcelField {
    /// Every field, in the order the screen lists them.
    pub const ALL: [ExcelField; 16] = [
        ExcelField::Component,
        ExcelField::System,
        ExcelField::Asset,
        ExcelField::Properties,
        ExcelField::Damage,
        ExcelField::Impact,
        ExcelField::Threat,
        ExcelField::Category,
        ExcelField::Feasibility,
        ExcelField::Treatment,
        ExcelField::Control,
        ExcelField::Goal,
        ExcelField::Claim,
        ExcelField::Scales,
        ExcelField::ScalingReason,
        ExcelField::Responsible,
    ];

    /// The column this field is mapped to in `m`, if any.
    #[must_use]
    pub fn column(self, m: &ExcelMapping) -> Option<usize> {
        match self {
            ExcelField::Component => m.component_col,
            ExcelField::System => m.system_col,
            ExcelField::Asset => m.asset_col,
            ExcelField::Properties => m.properties_col,
            ExcelField::Damage => m.damage_col,
            ExcelField::Impact => m.impact_col,
            ExcelField::Threat => m.threat_col,
            ExcelField::Category => m.category_col,
            ExcelField::Feasibility => m.feasibility_col,
            ExcelField::Treatment => m.treatment_col,
            ExcelField::Control => m.control_col,
            ExcelField::Goal => m.goal_col,
            ExcelField::Claim => m.claim_col,
            ExcelField::Scales => m.scales_col,
            ExcelField::ScalingReason => m.scaling_reason_col,
            ExcelField::Responsible => m.responsible_col,
        }
    }

    /// Maps this field to `col` in `m` (`None` leaves it unmapped).
    pub fn set_column(self, m: &mut ExcelMapping, col: Option<usize>) {
        let slot = match self {
            ExcelField::Component => &mut m.component_col,
            ExcelField::System => &mut m.system_col,
            ExcelField::Asset => &mut m.asset_col,
            ExcelField::Properties => &mut m.properties_col,
            ExcelField::Damage => &mut m.damage_col,
            ExcelField::Impact => &mut m.impact_col,
            ExcelField::Threat => &mut m.threat_col,
            ExcelField::Category => &mut m.category_col,
            ExcelField::Feasibility => &mut m.feasibility_col,
            ExcelField::Treatment => &mut m.treatment_col,
            ExcelField::Control => &mut m.control_col,
            ExcelField::Goal => &mut m.goal_col,
            ExcelField::Claim => &mut m.claim_col,
            ExcelField::Scales => &mut m.scales_col,
            ExcelField::ScalingReason => &mut m.scaling_reason_col,
            ExcelField::Responsible => &mut m.responsible_col,
        };
        *slot = col;
    }

    /// The label shown next to the field's column picker: the methodology's
    /// name for element kinds, a translated text for the rest.
    #[must_use]
    pub fn label(self, names: &ElementNamesDef, catalog: &Catalog) -> String {
        match self {
            ExcelField::Component => names.component.singular.to_string(),
            ExcelField::Asset => names.asset.singular.to_string(),
            ExcelField::Damage => names.damage_scenario.singular.to_string(),
            ExcelField::Threat => names.threat_scenario.singular.to_string(),
            ExcelField::Control => names.security_control.singular.to_string(),
            ExcelField::Goal => names.cybersecurity_goal.singular.to_string(),
            ExcelField::Claim => names.cybersecurity_claim.singular.to_string(),
            ExcelField::Feasibility => names.feasibility.to_string(),
            ExcelField::System => catalog.tr("excel-field-system"),
            ExcelField::Properties => catalog.tr("excel-field-properties"),
            ExcelField::Impact => catalog.tr("excel-field-impact"),
            ExcelField::Category => catalog.tr("excel-field-category"),
            ExcelField::Treatment => catalog.tr("excel-field-treatment"),
            ExcelField::Scales => catalog.tr("excel-field-scales"),
            ExcelField::ScalingReason => catalog.tr("excel-field-scaling-reason"),
            ExcelField::Responsible => catalog.tr("excel-field-responsible"),
        }
    }
}

/// Reads a workbook file, refusing one larger than [`MAX_XLSX_BYTES`]
/// without reading more than one byte past the cap.
///
/// # Errors
///
/// Returns the I/O error from opening or reading the file, or an
/// [`io::ErrorKind::InvalidData`] error when the file is larger than
/// [`MAX_XLSX_BYTES`].
pub fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_XLSX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_XLSX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            Phrase::Fixed("the workbook is larger than 16 MiB"),
        ));
    }
    Ok(bytes)
}

/// The Excel import screen: the opened workbook, the sheet and columns the
/// user chose, and the dry-run preview for them.
#[derive(Clone, Debug)]
pub struct ImportScreen {
    file_name: String,
    bytes: Vec<u8>,
    workbook: WorkbookData,
    requested: ExcelMapping,
    preview: Result<ExcelPreview, ExcelError>,
}

impl ImportScreen {
    /// Parses `bytes` as a workbook and previews it against `project` with
    /// the sheet and columns detected automatically.
    ///
    /// # Errors
    ///
    /// Returns [`ExcelError`] when `bytes` is not a readable `.xlsx`
    /// workbook. A preview that fails is kept in the screen instead.
    pub fn open(
        file_name: &str,
        bytes: Vec<u8>,
        project: &Project,
        actor: &str,
        now_ms: u64,
    ) -> Result<Self, ExcelError> {
        let workbook = read_workbook(&bytes)?;
        let requested = ExcelMapping::default();
        let preview = preview_import(project, &workbook, &requested, actor, now_ms);
        Ok(ImportScreen {
            file_name: file_name.to_owned(),
            bytes,
            workbook,
            requested,
            preview,
        })
    }

    /// Recomputes the preview against `project` (for example after the
    /// project changed).
    pub fn refresh(&mut self, project: &Project, actor: &str, now_ms: u64) {
        self.preview = preview_import(project, &self.workbook, &self.requested, actor, now_ms);
    }

    /// Switches to the sheet `name`, detects its columns again and refreshes
    /// the preview.
    pub fn choose_sheet(&mut self, name: &str, project: &Project, actor: &str, now_ms: u64) {
        self.requested = ExcelMapping {
            sheet: Some(name.to_owned()),
            ..ExcelMapping::default()
        };
        self.refresh(project, actor, now_ms);
    }

    /// Maps `field` to `col` (`None` unmaps it), keeping the other shown
    /// columns and the shown sheet, and refreshes the preview.
    pub fn set_column(
        &mut self,
        field: ExcelField,
        col: Option<usize>,
        project: &Project,
        actor: &str,
        now_ms: u64,
    ) {
        let mut m = self.mapping().clone();
        m.sheet = self.active_sheet().map(str::to_owned);
        field.set_column(&mut m, col);
        self.requested = m;
        self.refresh(project, actor, now_ms);
    }

    /// The name of the opened file.
    #[must_use]
    pub fn file_name(&self) -> &str {
        &self.file_name
    }

    /// The raw bytes of the opened file.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The current dry-run preview, or why it could not be built.
    ///
    /// # Errors
    ///
    /// Returns the [`ExcelError`] from the last preview, for example
    /// [`ExcelError::SheetNotFound`].
    pub fn preview(&self) -> Result<&ExcelPreview, &ExcelError> {
        self.preview.as_ref()
    }

    /// The mapping shown: the preview's effective mapping, or the requested
    /// one when the preview failed.
    #[must_use]
    pub fn mapping(&self) -> &ExcelMapping {
        match &self.preview {
            Ok(p) => &p.mapping,
            Err(_) => &self.requested,
        }
    }

    /// The names of the workbook's sheets, in workbook order.
    #[must_use]
    pub fn sheet_names(&self) -> Vec<&str> {
        self.workbook
            .sheets
            .iter()
            .map(|s| s.name.as_str())
            .collect()
    }

    /// The sheet shown: the one the preview used, or the requested one when
    /// the preview failed.
    #[must_use]
    pub fn active_sheet(&self) -> Option<&str> {
        match &self.preview {
            Ok(p) => Some(p.active_sheet.as_str()),
            Err(_) => self.requested.sheet.as_deref(),
        }
    }

    /// The header cells of the shown sheet (empty when no sheet matches).
    #[must_use]
    pub fn headers(&self) -> &[String] {
        let Some(active) = self.active_sheet() else {
            return &[];
        };
        self.workbook
            .sheets
            .iter()
            .find(|s| s.name == active)
            .map_or(&[], |s| s.headers.as_slice())
    }

    /// The operations the import would apply (empty when the preview failed).
    #[must_use]
    pub fn ops(&self) -> &[Op] {
        match &self.preview {
            Ok(p) => &p.ops,
            Err(_) => &[],
        }
    }

    /// Whether there is anything to import.
    #[must_use]
    pub fn can_apply(&self) -> bool {
        !self.ops().is_empty()
    }

    /// The preview's counts as `(label, count)` pairs, in the order the
    /// screen shows them (empty when the preview failed).
    #[must_use]
    pub fn counts(&self, names: &ElementNamesDef, catalog: &Catalog) -> Vec<(String, usize)> {
        let Ok(p) = &self.preview else {
            return Vec::new();
        };
        vec![
            (catalog.tr("excel-count-rows"), p.mapped_rows),
            (names.component.plural.to_string(), p.components_to_add),
            (catalog.tr("excel-count-systems"), p.systems_to_add),
            (names.asset.plural.to_string(), p.assets_to_add),
            (names.damage_scenario.plural.to_string(), p.damages_to_add),
            (names.threat_scenario.plural.to_string(), p.threats_to_add),
            (names.security_control.plural.to_string(), p.controls_to_add),
            (names.cybersecurity_goal.plural.to_string(), p.goals_to_add),
            (
                names.cybersecurity_claim.plural.to_string(),
                p.claims_to_add,
            ),
            (catalog.tr("excel-count-links"), p.updates_and_links),
        ]
    }
}
