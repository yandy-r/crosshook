//! The offline trainer info dialog's data: the trainer type catalog (read once) and
//! per-profile trainer hash verification.

use std::sync::Arc;

use super::{HealthDashboard, HealthEffect};
use crate::health::offline::{HashCheck, TrainerCatalog, TrainerType};
use crate::ServiceError;

impl HealthDashboard {
    /// The trainer type with catalog id `id`, once the catalog is read.
    pub fn trainer_type(&self, id: &str) -> Option<&TrainerType> {
        self.trainer_catalog
            .as_ref()?
            .types
            .iter()
            .find(|entry| entry.id == id)
    }

    /// Whether the trainer type catalog has been read.
    pub fn trainer_catalog_loaded(&self) -> bool {
        self.trainer_catalog.is_some()
    }

    /// Whether the last trainer type catalog read failed (retried on the next opening).
    pub fn trainer_catalog_failed(&self) -> bool {
        self.trainer_catalog_failed
    }

    /// Whether the catalog read says this is a Steam Deck.
    pub fn steam_deck(&self) -> bool {
        self.trainer_catalog.as_ref().is_some_and(|c| c.steam_deck)
    }

    /// The last hash verification for `name`: `Some(None)` while one runs.
    pub fn hash_check(&self, name: &str) -> Option<Option<&Result<HashCheck, ServiceError>>> {
        self.hashes.get(name).map(Option::as_ref)
    }

    pub(super) fn trainer_info_opened(&mut self) -> Vec<HealthEffect> {
        if std::mem::replace(&mut self.trainer_types_requested, true) {
            return Vec::new();
        }
        vec![HealthEffect::LoadTrainerTypes]
    }

    pub(super) fn trainer_types_loaded(&mut self, result: Result<TrainerCatalog, ServiceError>) {
        match result {
            Ok(catalog) => {
                self.trainer_catalog = Some(Arc::new(catalog));
                self.trainer_catalog_failed = false;
            }
            // Retried on the next opening.
            Err(_) => {
                self.trainer_types_requested = false;
                self.trainer_catalog_failed = true;
            }
        }
    }

    pub(super) fn verify_hash(&mut self, name: String) -> Vec<HealthEffect> {
        if matches!(self.hashes.get(&name), Some(None)) {
            return Vec::new();
        }
        self.hashes.insert(name.clone(), None);
        vec![HealthEffect::VerifyHash { name }]
    }
}
