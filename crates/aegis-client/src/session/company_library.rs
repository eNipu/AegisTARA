use std::collections::BTreeMap;

use aegis_model::library::{LibraryItem, LibraryPack};
use aegis_model::{ElementRef, Op, StepTarget};

use crate::company_library::{decode_company_pack, filled_company_pack};
use crate::library::{InsertMode, InsertOptions};
use crate::phrase::{Explain as _, Phrase};
use crate::state::{CompanyLibraryLoad, CompanyLibraryOffer, CompanyLibraryView};

use super::{Actor, Arc, CredentialProvider, Edit, Internal, Mode, Severity, TreeId, pb};

const OFFLINE: Phrase = Phrase::Fixed("The company library is offline.");
const UNWRITABLE: Phrase = Phrase::Fixed("The library item cannot be written.");

#[derive(Default)]
pub(super) struct CompanyLibrary {
    pub(super) view: CompanyLibraryView,
    pub(super) offer: Option<CompanyLibraryOffer>,
    list_generation: u64,
    item_generation: u64,
}

pub(super) enum CompanyEvent {
    List(u64, Result<Arc<Vec<pb::CompanyLibrarySummary>>, String>),
    Item(u64, Result<Arc<LibraryPack>, String>),
    Write(Result<pb::CompanyLibrarySummary, String>),
}

impl<P: CredentialProvider> Actor<P> {
    pub(super) fn load_company_library(&mut self) {
        let language = self.config.language;
        let Some(open) = self.open.as_mut().filter(|o| !o.resyncing) else {
            return;
        };
        open.company.list_generation += 1;
        if self.conn.is_none() {
            open.company.view.list = CompanyLibraryLoad::Failed(OFFLINE.text_for(language));
            return;
        }
        open.company.view.list = CompanyLibraryLoad::Loading;
        let (epoch, id, generation) = (open.epoch, open.id.clone(), open.company.list_generation);
        self.spawn(move |conn| async move {
            let result = conn
                .list_company_library(&id)
                .await
                .map(|r| Arc::new(r.items))
                .map_err(|e| e.text_for(language));
            Internal::Company(epoch, CompanyEvent::List(generation, result))
        });
    }

    pub(super) fn load_company_item(&mut self, item_id: String) {
        let language = self.config.language;
        let Some(open) = self.open.as_mut().filter(|o| !o.resyncing) else {
            return;
        };
        open.company.item_generation += 1;
        open.company.view.item = Some((
            item_id.clone(),
            if self.conn.is_some() {
                CompanyLibraryLoad::Loading
            } else {
                CompanyLibraryLoad::Failed(OFFLINE.text_for(language))
            },
        ));
        let (epoch, id, generation) = (open.epoch, open.id.clone(), open.company.item_generation);
        self.spawn(move |conn| async move {
            let result = match conn.get_company_library_item(&id, &item_id).await {
                Ok(reply) => decode_company_pack(&reply.pack, &item_id)
                    .map(Arc::new)
                    .map_err(|e| e.text_for(language)),
                Err(e) => Err(e.text_for(language)),
            };
            Internal::Company(epoch, CompanyEvent::Item(generation, result))
        });
    }

    fn begin_company_write(&mut self) -> Option<(u64, String)> {
        let language = self.config.language;
        let open = self.open.as_mut().filter(|o| !o.resyncing && !o.ending)?;
        if self.company_writing || self.drain.is_some() {
            return None;
        }
        if self.conn.is_none() {
            open.company.view.write_result = Some(Err(OFFLINE.text_for(language)));
            return None;
        }
        self.company_writing = true;
        open.company.view.write_result = None;
        Some((open.epoch, open.id.clone()))
    }

    pub(super) fn save_company_draft(&mut self, item: LibraryItem, sources: String, confirm: bool) {
        let Some((epoch, project_id)) = self.begin_company_write() else {
            return;
        };
        let language = self.config.language;
        self.spawn(move |conn| async move {
            let result = match serde_json::to_vec(&item) {
                Ok(bytes) => conn
                    .create_company_library_draft(pb::CreateCompanyLibraryDraftRequest {
                        project_id,
                        item_json: bytes.into(),
                        attribution: sources,
                        confirm_internal_sharing: confirm,
                    })
                    .await
                    .map_err(|e| e.text_for(language)),
                Err(_) => Err(UNWRITABLE.text_for(language)),
            };
            Internal::Company(epoch, CompanyEvent::Write(result))
        });
    }

    pub(super) fn set_company_state(&mut self, item_id: String, state: pb::CompanyLibraryState) {
        let Some((epoch, project_id)) = self.begin_company_write() else {
            return;
        };
        let language = self.config.language;
        let request = pb::SetCompanyLibraryStateRequest {
            project_id,
            item_id,
            state: state.into(),
        };
        self.spawn(move |conn| async move {
            let result = conn
                .set_company_library_state(request)
                .await
                .map_err(|e| e.text_for(language));
            Internal::Company(epoch, CompanyEvent::Write(result))
        });
    }

    pub(super) fn on_company_event(&mut self, epoch: u64, event: CompanyEvent) {
        if matches!(event, CompanyEvent::Write(_)) {
            self.company_writing = false;
        }
        let Some(open) = self.open.as_mut().filter(|o| o.epoch == epoch) else {
            return;
        };
        let company = &mut open.company;
        match event {
            CompanyEvent::List(generation, result) if generation == company.list_generation => {
                company.view.list = load_result(result);
            }
            CompanyEvent::Item(generation, result) if generation == company.item_generation => {
                if let Some((_, status)) = &mut company.view.item {
                    *status = load_result(result);
                }
            }
            CompanyEvent::Write(result) => {
                let refresh = result.is_ok();
                company.view.write_result = Some(result);
                if refresh {
                    self.load_company_library();
                }
            }
            _ => {}
        }
    }

    pub(super) fn insert_company_item(
        &mut self,
        item_id: String,
        mode: InsertMode,
        options: InsertOptions,
        slots: &BTreeMap<String, String>,
    ) {
        let result = (|| {
            let open = self
                .open
                .as_ref()
                .filter(|o| {
                    o.mode == Mode::Editing
                        && !o.resyncing
                        && !o.ending
                        && self.drain.is_none()
                        && self.conn.is_some()
                })
                .ok_or(Phrase::Fixed("The project is not accepting edits."))?;
            let view = &open.company.view;
            if !matches!(&view.list, CompanyLibraryLoad::Ready(rows) if rows.iter().any(|r|
                r.item_id == item_id && r.state() == pb::CompanyLibraryState::Approved))
            {
                return Err("Select an approved company library item.".into());
            }
            let Some((_, CompanyLibraryLoad::Ready(pack))) =
                view.item.as_ref().filter(|(id, _)| id == &item_id)
            else {
                return Err("Load the selected company library item first.".into());
            };
            filled_company_pack(pack, slots).map_err(|e| e.phrase())
        })();
        match result {
            Ok(pack) => {
                self.edit_with_company_use(
                    &Edit::InsertLibraryItem {
                        pack: Arc::new(pack),
                        item: 0,
                        mode,
                        options,
                    },
                    Some(item_id),
                );
            }
            Err(error) => self.notice(Severity::Error, error),
        }
    }
}

fn load_result<T>(result: Result<T, String>) -> CompanyLibraryLoad<T> {
    match result {
        Ok(value) => CompanyLibraryLoad::Ready(value),
        Err(error) => CompanyLibraryLoad::Failed(error),
    }
}

pub(super) fn insert_tree(mode: &InsertMode) -> TreeId {
    match *mode {
        InsertMode::NewTree { id, .. } => id,
        InsertMode::UnderGate { tree, .. } | InsertMode::InPlaceOfLeaf { tree, .. } => tree,
    }
}

pub(super) fn affects_tree(op: &Op, id: TreeId) -> bool {
    match *op {
        Op::AddAttackTree { id: tree, .. }
        | Op::RemoveAttackTree { id: tree }
        | Op::AddTreeNode { tree, .. }
        | Op::RemoveTreeNode { tree, .. }
        | Op::LinkTreeNode { tree, .. }
        | Op::UnlinkTreeNode { tree, .. }
        | Op::RenameTreeNode { tree, .. }
        | Op::SetTreeNodeGate { tree, .. }
        | Op::SetTreeNodeKind { tree, .. }
        | Op::SetReviewMark { tree, .. }
        | Op::SetStepMitigation { tree, .. }
        | Op::UseSharedStep { tree, .. }
        | Op::UnuseSharedStep { tree, .. }
        | Op::UseFragment { tree, .. }
        | Op::UnuseFragment { tree, .. }
        | Op::NeedStepCondition { tree, .. }
        | Op::UnneedStepCondition { tree, .. } => tree == id,
        Op::SetStepFeasibility { target, .. }
        | Op::SetStepFactor { target, .. }
        | Op::SetStepVia { target, .. }
        | Op::SetStepAttackType { target, .. }
        | Op::SetStepAttackerType { target, .. } => {
            matches!(target, StepTarget::Step(tree, _) if tree == id)
        }
        Op::SetDescription { target, .. }
        | Op::SetDescriptionTranslation { target, .. }
        | Op::SetExternalRefs { target, .. }
        | Op::NeedCondition {
            element: target, ..
        }
        | Op::UnneedCondition {
            element: target, ..
        } => target == ElementRef::Tree(id),
        Op::SetTraceLink { from, to, .. } => {
            from == ElementRef::Tree(id) || to == ElementRef::Tree(id)
        }
        _ => false,
    }
}
