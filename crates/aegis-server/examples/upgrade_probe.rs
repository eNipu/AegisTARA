//! The client half of `scripts/upgrade-restore-test.sh` (job 245): writes
//! known data to a running server and prints what a customer would lose if
//! an upgrade or a restore went wrong.
//!
//! ```text
//! upgrade_probe wait   <url>   until the server answers (60 s at most)
//! upgrade_probe seed   <url>   two projects with ops, review notes, a baseline
//! upgrade_probe extend <url>   one more op and one more note per project
//! upgrade_probe dump   <url>   every project, its history, review record,
//!                              baselines and VerifyAudit, as stable text
//! ```
//!
//! It logs in with password login as `AEGIS_PROBE_USER` (default `admin`)
//! and `AEGIS_PROBE_PASSWORD`. It speaks the engine contract the server
//! reports, so the same probe drives the previous release and this one.
//! `dump` exits 1 when a project's audit chain or review record is broken.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aegis_model::{AssetId, Methodology, Op, OpCodec, Project, Provenance};
use aegis_server::pb;
use aegis_server::pb::accounts_client::AccountsClient;
use aegis_server::pb::aegis_client::AegisClient;
use bytes::Bytes;
use tonic::metadata::MetadataValue;
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::{Channel, Endpoint};
use tonic::{Request, Status};

const METHODOLOGY: &str = "iso21434-r155";
const PROJECTS: [&str; 2] = ["Upgrade probe brake", "Upgrade probe gateway"];

type Error = Box<dyn std::error::Error>;
type Client = AegisClient<InterceptedService<Channel, Headers>>;

/// The session token and the server's own engine contract on every call.
#[derive(Clone, Default)]
struct Headers {
    token: Option<MetadataValue<tonic::metadata::Ascii>>,
    semantics: Option<MetadataValue<tonic::metadata::Ascii>>,
    protocol: Option<MetadataValue<tonic::metadata::Ascii>>,
}

impl Interceptor for Headers {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        let md = request.metadata_mut();
        if let Some(t) = &self.token {
            md.insert("authorization", t.clone());
        }
        if let (Some(s), Some(p)) = (&self.semantics, &self.protocol) {
            md.insert(pb::ENGINE_SEMANTICS_HEADER, s.clone());
            md.insert(pb::PROTOCOL_VERSION_HEADER, p.clone());
        }
        Ok(request)
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [cmd, url] if cmd == "wait" => wait(url).await,
        [cmd, url] if cmd == "seed" => async { seed(&mut login(url).await?).await }.await,
        [cmd, url] if cmd == "extend" => async { extend(&mut login(url).await?).await }.await,
        [cmd, url] if cmd == "dump" => {
            async {
                if dump(&mut login(url).await?).await? {
                    Ok(())
                } else {
                    Err("an audit chain or review record is broken".into())
                }
            }
            .await
        }
        _ => Err("usage: upgrade_probe wait|seed|extend|dump <url>".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("upgrade_probe: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn channel(url: &str) -> Result<Channel, Error> {
    Ok(Endpoint::from_shared(url.to_owned())?
        .connect_timeout(Duration::from_secs(5))
        .connect()
        .await?)
}

async fn wait(url: &str) -> Result<(), Error> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let attempt = async {
            AccountsClient::new(channel(url).await?)
                .get_login_options(pb::GetLoginOptionsRequest {})
                .await?;
            Ok::<(), Error>(())
        };
        match attempt.await {
            Ok(()) => return Ok(()),
            Err(e) if Instant::now() > deadline => return Err(e),
            Err(_) => tokio::time::sleep(Duration::from_millis(250)).await,
        }
    }
}

async fn login(url: &str) -> Result<Client, Error> {
    let user = std::env::var("AEGIS_PROBE_USER").unwrap_or_else(|_| "admin".to_owned());
    let password =
        std::env::var("AEGIS_PROBE_PASSWORD").map_err(|_| "AEGIS_PROBE_PASSWORD is required")?;
    let channel = channel(url).await?;
    let session = AccountsClient::new(channel.clone())
        .log_in(pb::LogInRequest {
            username: user,
            password,
            client_name: "upgrade-probe".into(),
        })
        .await?
        .into_inner();
    let mut headers = Headers {
        token: Some(format!("Bearer {}", session.session_token).parse()?),
        ..Headers::default()
    };
    let info = AegisClient::with_interceptor(channel.clone(), headers.clone())
        .get_server_info(pb::GetServerInfoRequest {})
        .await?
        .into_inner();
    // A server from before the contract (ADR 0075) reports 0: send nothing.
    if info.engine_semantics_version != 0 {
        headers.semantics = Some(info.engine_semantics_version.to_string().parse()?);
        headers.protocol = Some(info.protocol_version.to_string().parse()?);
    }
    Ok(AegisClient::with_interceptor(channel, headers))
}

fn methodology() -> Result<Arc<Methodology>, Error> {
    Ok(Arc::new(Methodology::iso21434_r155()?))
}

async fn probe_projects(client: &mut Client) -> Result<Vec<pb::ProjectSummary>, Error> {
    let mut projects: Vec<_> = client
        .list_projects(pb::ListProjectsRequest {})
        .await?
        .into_inner()
        .projects
        .into_iter()
        .filter(|p| PROJECTS.contains(&p.name.as_str()))
        .collect();
    projects.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(projects)
}

/// Ops that a server from any 1.x release understands: one asset, damage,
/// threat and its attack tree.
fn starter_ops(m: &Methodology) -> Result<Vec<Op>, Error> {
    use aegis_model::{AttackTree, DamageId, GateKind, Node, NodeId, ThreatId, TreeId};
    let missing = || "the built-in methodology lacks a probe key";
    let integrity = m.property("integrity").ok_or_else(missing)?;
    let tampering = m.threat_category("tampering").ok_or_else(missing)?;
    let safety = m.impact_category("safety").ok_or_else(missing)?;
    let severe = m.level(safety, "severe").ok_or_else(missing)?;
    let low = m.feasibility_level("low").ok_or_else(missing)?;
    let (asset, damage, threat, tree) = (
        AssetId::new_v7(),
        DamageId::new_v7(),
        ThreatId::new_v7(),
        TreeId::new_v7(),
    );
    let step = NodeId::new_v7();
    let mut t = AttackTree::new(NodeId::new_v7(), Node::gate(GateKind::Or, "Compromise ECU"))?;
    t.add_child(t.root(), step, Node::step("Flash modified firmware"))?;
    Ok(vec![
        Op::AddAsset {
            id: asset,
            name: "Brake ECU".into(),
            properties: [integrity].into_iter().collect(),
            provenance: Provenance::default(),
        },
        Op::AddDamageScenario {
            id: damage,
            name: "Vehicle cannot brake".into(),
            impacts: vec![(safety, severe)],
            provenance: Provenance::default(),
        },
        Op::AddThreatScenario {
            id: threat,
            name: "Modify brake firmware".into(),
            asset,
            category: tampering,
            catalog_refs: vec![],
            damages: vec![damage],
            provenance: Provenance::default(),
        },
        Op::AddAttackTree {
            role: Default::default(),
            id: tree,
            tree: t,
            step_feasibility: vec![(step, low)],
            provenance: Provenance::default(),
        },
        Op::SetThreatAttackTree {
            threat,
            tree: Some(tree),
            provenance: Provenance::default(),
        },
    ])
}

async fn submit(
    client: &mut Client,
    project: &str,
    ops: &[Op],
    codec: &OpCodec,
) -> Result<u64, Error> {
    let lease = client
        .acquire_lock(pb::LockRequest {
            project_id: project.into(),
        })
        .await?
        .into_inner();
    let (base_seq, _) = open(client, project, &methodology()?).await?;
    let encoded = ops
        .iter()
        .map(|op| codec.encode(op).map(Bytes::from))
        .collect::<Result<Vec<_>, _>>()?;
    let last = client
        .submit_ops(pb::SubmitOpsRequest {
            project_id: project.into(),
            lock_token: lease.token.clone(),
            base_seq,
            ops: encoded,
            company_library_item_ids: Vec::new(),
        })
        .await?
        .into_inner()
        .last_seq;
    client
        .release_lock(pb::ReleaseLockRequest {
            project_id: project.into(),
            token: lease.token,
        })
        .await?;
    Ok(last)
}

async fn note(
    client: &mut Client,
    project: &str,
    thread: &str,
    kind: pb::ReviewKind,
    seq: u64,
    text: &str,
) -> Result<String, Error> {
    Ok(client
        .add_review_entry(pb::AddReviewEntryRequest {
            project_id: project.into(),
            kind: kind.into(),
            thread_id: thread.into(),
            target: if thread.is_empty() {
                "project".into()
            } else {
                String::new()
            },
            op_seq: seq,
            text: text.into(),
        })
        .await?
        .into_inner()
        .thread_id)
}

async fn seed(client: &mut Client) -> Result<(), Error> {
    if !probe_projects(client).await?.is_empty() {
        return Err("this server already holds probe projects".into());
    }
    let m = methodology()?;
    let codec = OpCodec::new(Arc::clone(&m));
    for name in PROJECTS {
        let id = client
            .create_project(pb::CreateProjectRequest {
                name: name.into(),
                methodology_key: METHODOLOGY.into(),
            })
            .await?
            .into_inner()
            .project
            .ok_or("CreateProject returned no project")?
            .project_id;
        let seq = submit(client, &id, &starter_ops(&m)?, &codec).await?;
        let thread = note(client, &id, "", pb::ReviewKind::Note, seq, "Is low right?").await?;
        note(
            client,
            &id,
            &thread,
            pb::ReviewKind::Note,
            seq,
            "Yes: needs a bench.",
        )
        .await?;
        note(client, &id, &thread, pb::ReviewKind::Resolve, seq, "").await?;
        client
            .create_baseline(pb::CreateBaselineRequest {
                project_id: id.clone(),
                name: "Before upgrade".into(),
            })
            .await?;
        println!("seeded {name} {id} through seq {seq}");
    }
    Ok(())
}

async fn extend(client: &mut Client) -> Result<(), Error> {
    let m = methodology()?;
    let codec = OpCodec::new(Arc::clone(&m));
    let integrity = m.property("integrity").ok_or("no integrity property")?;
    let projects = probe_projects(client).await?;
    if projects.len() != PROJECTS.len() {
        return Err(format!(
            "expected {} probe projects, found {}",
            PROJECTS.len(),
            projects.len()
        )
        .into());
    }
    for p in projects {
        let op = Op::AddAsset {
            id: AssetId::new_v7(),
            name: "Gateway after upgrade".into(),
            properties: [integrity].into_iter().collect(),
            provenance: Provenance::default(),
        };
        let seq = submit(client, &p.project_id, &[op], &codec).await?;
        note(
            client,
            &p.project_id,
            "",
            pb::ReviewKind::Note,
            seq,
            "Added after the upgrade.",
        )
        .await?;
        println!("extended {} to seq {seq}", p.name);
    }
    Ok(())
}

async fn open(
    client: &mut Client,
    project: &str,
    m: &Arc<Methodology>,
) -> Result<(u64, Project), Error> {
    let mut stream = client
        .open_project(pb::OpenProjectRequest {
            project_id: project.into(),
        })
        .await?
        .into_inner();
    let mut bytes = Vec::new();
    let mut last_seq = None;
    while let Some(chunk) = stream.message().await? {
        if let Some(h) = chunk.header {
            last_seq = Some(h.last_seq);
        }
        bytes.extend_from_slice(&chunk.data);
    }
    let last_seq = last_seq.ok_or("OpenProject sent no header")?;
    Ok((last_seq, Project::load(bytes.as_slice(), Arc::clone(m))?))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Prints the probe projects as stable text; `false` if any chain is broken.
async fn dump(client: &mut Client) -> Result<bool, Error> {
    let m = methodology()?;
    let projects = probe_projects(client).await?;
    if projects.len() != PROJECTS.len() {
        return Err(format!(
            "expected {} probe projects, found {}",
            PROJECTS.len(),
            projects.len()
        )
        .into());
    }
    let mut intact = true;
    for p in projects {
        let id = p.project_id.clone();
        println!(
            "project {id} {:?} {}@{} created {}",
            p.name, p.methodology_key, p.methodology_version, p.created_ms
        );
        let (seq, project) = open(client, &id, &m).await?;
        println!("  content seq {seq} {}", project.snapshot_digest()?);

        let audit = client
            .verify_audit(pb::VerifyAuditRequest {
                project_id: id.clone(),
            })
            .await?
            .into_inner();
        intact &= audit.intact;
        println!(
            "  audit intact {} ops {} head {} first_bad_seq {} first_bad_review {}",
            audit.intact,
            audit.verified_ops,
            hex(&audit.head_hash),
            audit.first_bad_seq,
            audit.first_bad_review_entry
        );

        let history = client
            .list_history(pb::ListHistoryRequest {
                project_id: id.clone(),
                limit: 1000,
            })
            .await?
            .into_inner();
        for h in history.entries {
            println!(
                "  history {} {} {} {}",
                h.seq, h.actor, h.timestamp_ms, h.kind
            );
        }

        let review = client
            .list_review_entries(pb::ListReviewEntriesRequest {
                project_id: id.clone(),
                include_change_status: false,
            })
            .await?
            .into_inner();
        intact &= review.intact;
        println!("  review intact {}", review.intact);
        for r in review.entries {
            println!(
                "  review {} {} thread {} kind {} target {:?} seq {} by {} at {} {:?}",
                r.ordinal,
                r.entry_id,
                r.thread_id,
                r.kind,
                r.target,
                r.op_seq,
                r.author,
                r.created_ms,
                r.text
            );
        }

        let baselines = client
            .list_baselines(pb::ListBaselinesRequest {
                project_id: id.clone(),
            })
            .await?
            .into_inner();
        for b in baselines.baselines {
            println!(
                "  baseline {} {:?} seq {} by {} at {} bytes {}",
                b.baseline_id, b.name, b.seq, b.created_by, b.created_ms, b.snapshot_bytes
            );
        }
    }
    Ok(intact)
}
