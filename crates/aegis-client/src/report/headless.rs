//! The report without a window (RPT-07), for CI pipelines: `aegis report`.
//!
//! It logs in with a user name and password, downloads a server project (or
//! one of its baselines), writes the same file the desktop export writes,
//! records the export in the server's event log and logs out. Unlike the
//! desktop, a figure that cannot be downloaded fails the run: a pipeline
//! must not publish an incomplete report.

use std::path::PathBuf;
use std::sync::Arc;

use aegis_proto as pb;

use super::{ExportKind, FigureAttachment, ReportContext, ReportOptions, ReportProfile};
use crate::connection::{Connection, PasswordLogin, Public};
use crate::error::ClientError;
use crate::session::{figure_from_pb, load_snapshot};
use crate::settings::Settings;
use crate::transport::TransportKind;
use crate::workspace::Workspace;

/// The command line help.
pub const USAGE: &str = "usage: aegis report --server <url> --project <name or id> \
--format <pdf|docx|html|xlsx|csv> --out <file>
    [--baseline <name or id>]  report a baseline instead of the current project
    [--profile <name>]         a report profile saved in the settings file
    [--settings <file>]        settings file with the profiles (default: the app's)
    [--transport <auto|grpc|grpc-web>]
The login is read from AEGIS_USERNAME and AEGIS_PASSWORD.";

/// One report to write.
#[derive(Clone, Debug)]
pub struct Request {
    /// The server address.
    pub server: String,
    /// How to talk to it.
    pub transport: TransportKind,
    /// The project's name or ID.
    pub project: String,
    /// A baseline's name or ID; `None` reports the current project.
    pub baseline: Option<String>,
    /// The file format.
    pub kind: ExportKind,
    /// The report profile.
    pub profile: ReportProfile,
    /// The file to write.
    pub out: PathBuf,
}

impl Request {
    /// Reads the arguments after `aegis report`, and the profile they name.
    ///
    /// # Errors
    ///
    /// A message for the user: an unknown, repeated or missing option, an
    /// unreadable settings file or an unknown profile.
    pub fn parse(args: &[String]) -> Result<Request, String> {
        const NAMES: [&str; 8] = [
            "--server",
            "--project",
            "--format",
            "--out",
            "--baseline",
            "--profile",
            "--settings",
            "--transport",
        ];
        let mut values: [Option<&str>; 8] = [None; 8];
        let mut args = args.iter();
        while let Some(name) = args.next() {
            let slot = NAMES
                .iter()
                .position(|n| n == name)
                .and_then(|i| values.get_mut(i))
                .ok_or_else(|| format!("unknown option {name:?}"))?;
            let value = args.next().ok_or_else(|| format!("{name} needs a value"))?;
            if slot.replace(value).is_some() {
                return Err(format!("{name} is given twice"));
            }
        }
        let [
            server,
            project,
            format,
            out,
            baseline,
            profile,
            settings,
            transport,
        ] = values;
        let server = server.ok_or("--server is required")?;
        let kind = match format.ok_or("--format is required")? {
            "pdf" => ExportKind::ReportPdf,
            "docx" => ExportKind::ReportDocx,
            "html" => ExportKind::Report,
            "xlsx" => ExportKind::ReportXlsx,
            "csv" => ExportKind::RiskRegister,
            other => return Err(format!("unknown format {other:?}")),
        };
        Ok(Request {
            server: server.to_owned(),
            transport: TransportKind::parse(transport.unwrap_or("auto"), server)
                .map_err(|e| e.to_string())?,
            project: project.ok_or("--project is required")?.to_owned(),
            baseline: baseline.map(str::to_owned),
            kind,
            profile: read_profile(settings, profile)?,
            out: PathBuf::from(out.ok_or("--out is required")?),
        })
    }
}

/// The profile `name` (or the active one) from the settings file. A named
/// file must be readable; the app's own file may be missing.
fn read_profile(file: Option<&str>, name: Option<&str>) -> Result<ReportProfile, String> {
    let settings = match file {
        Some(path) => {
            let text =
                std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
            serde_json::from_str(&text)
                .map_err(|e| format!("{path} is not a settings file: {e}"))?
        }
        None => crate::settings::config_dir()
            .map(|dir| Settings::load(&Settings::path_in(&dir)))
            .unwrap_or_default(),
    };
    let Some(name) = name else {
        return Ok(settings.report_profile());
    };
    if let Some(found) = settings.report_profiles.iter().find(|p| p.name == name) {
        return Ok(found.clone());
    }
    let default = ReportProfile::default();
    if name == default.name {
        return Ok(default);
    }
    let known: Vec<&str> = settings
        .report_profiles
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    Err(format!(
        "no report profile named {name:?}; saved: {known:?}"
    ))
}

/// The one item whose ID or name is `wanted`.
fn pick<'a, T>(
    what: &str,
    wanted: &str,
    items: &'a [T],
    id_and_name: impl Fn(&T) -> (&str, &str),
) -> Result<&'a T, String> {
    if let Some(item) = items.iter().find(|i| id_and_name(i).0 == wanted) {
        return Ok(item);
    }
    let mut named = items.iter().filter(|i| id_and_name(i).1 == wanted);
    match (named.next(), named.next()) {
        (Some(item), None) => Ok(item),
        (None, _) => Err(format!("no {what} named {wanted:?}")),
        (Some(_), Some(_)) => Err(format!(
            "more than one {what} is named {wanted:?}; give its ID"
        )),
    }
}

/// Logs in, writes the report and logs out.
///
/// # Errors
///
/// A message for the user. No file is written on an error.
pub async fn run(request: Request, username: &str, password: &str) -> Result<(), String> {
    let text = |e: ClientError| e.to_string();
    let public = Public::connect(&request.server, request.transport)
        .await
        .map_err(text)?;
    let session = public
        .log_in(username, password, "aegis report")
        .await
        .map_err(text)?;
    let login = Arc::new(PasswordLogin::new());
    login
        .set(&request.server, Some(session.token))
        .map_err(|e| e.to_string())?;
    let conn = Connection::connect_with(&request.server, request.transport, login)
        .await
        .map_err(text)?;
    let result = write(&conn, request, session.user).await;
    if let Err(e) = conn.log_out().await {
        tracing::warn!(error = %e, "the session was not ended; it expires on its own");
    }
    result
}

async fn write(
    conn: &Connection<PasswordLogin>,
    request: Request,
    user: pb::UserInfo,
) -> Result<(), String> {
    let text = |e: ClientError| e.to_string();
    let Request {
        project,
        baseline,
        kind,
        mut profile,
        out,
        ..
    } = request;
    let projects = conn.list_projects().await.map_err(text)?;
    let summary = pick("project", &project, &projects, |p| (&p.project_id, &p.name))?;
    let id = summary.project_id.as_str();
    let compare = profile.filters.baseline.clone();
    let baselines = if baseline.is_some() || compare.is_some() {
        conn.baselines(id).await.map_err(text)?
    } else {
        Vec::new()
    };
    let load_baseline = async |wanted: &str| {
        let info = pick("baseline", wanted, &baselines, |b| {
            (&b.baseline_id, &b.name)
        })?;
        let (seq, snapshot) = conn.baseline(id, &info.baseline_id).await.map_err(text)?;
        let (_, model) = load_snapshot(
            conn,
            &info.methodology_key,
            &info.methodology_version,
            snapshot,
        )
        .await
        .map_err(text)?;
        Ok::<_, String>((seq, model))
    };
    let (seq, model) = match &baseline {
        Some(wanted) => load_baseline(wanted).await?,
        None => {
            let downloaded = conn.open_project(id).await.map_err(text)?;
            let (_, model) = load_snapshot(
                conn,
                &summary.methodology_key,
                &summary.methodology_version,
                downloaded.snapshot,
            )
            .await
            .map_err(text)?;
            if profile.review_notes {
                let answer = conn.review_entries(id).await.map_err(text)?;
                profile.review =
                    crate::review::checked_threads(&answer).map_err(|e| e.to_string())?;
            }
            // Figures belong to the current project, not to a baseline.
            if profile.figures.is_empty() {
                profile.figures = figures(conn, id).await.map_err(text)?;
            }
            (downloaded.last_seq, model)
        }
    };
    let baseline_project = match &compare {
        Some(wanted) => Some(Arc::new(load_baseline(wanted).await?.1)),
        None => None,
    };
    if kind != ExportKind::RiskRegister {
        let missing = crate::systems::missing_system_names(&model, &profile.filters.systems);
        if !missing.is_empty() {
            return Err(format!("no system of this project is named {missing:?}"));
        }
    }
    // Only live systems reach the audit detail and the report.
    profile.filters.systems = crate::systems::view_names(
        &model,
        &crate::systems::view_of_names(&model, &profile.filters.systems),
    );
    let detail = profile.audit_summary();
    let ctx = ReportContext {
        project: summary.name.clone(),
        user: user.display_name,
        now_ms: now_ms(),
        seq,
        unsaved: false,
        community: false,
    };
    tokio::task::spawn_blocking(move || {
        let ws = Workspace::new(model, seq);
        let opts = ReportOptions {
            profile,
            baseline_project,
        };
        let bytes =
            super::export_bytes(&ws, kind, &ctx, &opts, None, false).map_err(|e| e.to_string())?;
        crate::settings::write_private_file(&out, &bytes)
            .map_err(|e| format!("cannot write {}: {e}", out.display()))
    })
    .await
    .map_err(|_| "the export was interrupted".to_owned())??;
    if let Err(e) = conn.record_export(id, kind.audit_name(), &detail).await {
        // The file is written either way, as in the desktop app.
        tracing::warn!(error = %e, "the export was not recorded on the server");
    }
    Ok(())
}

async fn figures(
    conn: &Connection<PasswordLogin>,
    project: &str,
) -> Result<Vec<FigureAttachment>, ClientError> {
    let infos = conn.list_figures(project).await?;
    let mut out = Vec::with_capacity(infos.len());
    for info in infos {
        let (_, data) = conn.get_figure(project, &info.figure_id).await?;
        out.push(figure_from_pb(info, data));
    }
    Ok(out)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
