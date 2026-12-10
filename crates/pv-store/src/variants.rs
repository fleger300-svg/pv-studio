//! Variants of a project, as in PVsyst: named copies of the whole project kept in the same
//! file, to compare several versions of one installation.
//!
//! The usual tables always hold the variant being edited (the active one). Every variant,
//! the active one included, also has a row in `variant` with a JSON copy of the project and
//! the key figures computed by the caller. The active row is refreshed whenever it is left
//! (another variant opened or a new one made), so the other rows are always up to date.
//! Opening another variant clears the undo journal: its commands belong to the variant
//! that was left.

use pv_model::command::keys;
use pv_model::{CommandError, Project};
use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

use crate::store::insert_project;
use crate::{ProjectStore, StoreError};

/// One variant (without its project copy).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantRecord {
    pub id: Uuid,
    pub name: String,
    pub created_at: String,
    pub updated_at: String,
    /// The variant held by the project tables (being edited).
    pub active: bool,
    /// Key figures stored by the caller when the variant was last left or refreshed.
    pub figures_json: Option<String>,
}

fn unknown(id: Uuid) -> StoreError {
    StoreError::Command(CommandError::new(keys::VARIANT_UNKNOWN).with_text("id", id.to_string()))
}

fn checked_name(name: &str) -> Result<String, StoreError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(StoreError::Command(CommandError::new(
            keys::VARIANT_NAME_EMPTY,
        )));
    }
    Ok(name.to_owned())
}

impl ProjectStore {
    /// The project's variants, in creation order (empty until the first one is made).
    ///
    /// # Errors
    /// Storage errors.
    pub fn variants(&self) -> Result<Vec<VariantRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, created_at, updated_at, active, figures_json
               FROM variant ORDER BY ord",
        )?;
        let rows = stmt.query_map([], |r| {
            let id: String = r.get(0)?;
            Ok((
                id,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get::<_, i64>(4)?,
                r.get(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, created_at, updated_at, active, figures_json) = row?;
            out.push(VariantRecord {
                id: Uuid::parse_str(&id).map_err(|e| StoreError::Corrupt(e.to_string()))?,
                name,
                created_at,
                updated_at,
                active: active == 1,
                figures_json,
            });
        }
        Ok(out)
    }

    /// The active variant, if the project has variants.
    ///
    /// # Errors
    /// Storage errors.
    pub fn active_variant(&self) -> Result<Option<Uuid>, StoreError> {
        let id: Option<String> = self
            .conn
            .query_row("SELECT id FROM variant WHERE active = 1", [], |r| r.get(0))
            .optional()?;
        id.map(|s| Uuid::parse_str(&s).map_err(|e| StoreError::Corrupt(e.to_string())))
            .transpose()
    }

    /// Stores the current state and `figures_json` in the active variant; when the project
    /// has no variant yet, the current state becomes the first one, named `base_name`.
    ///
    /// # Errors
    /// Storage errors, `errors.variant.nameEmpty`.
    pub fn save_active_variant(
        &mut self,
        base_name: &str,
        figures_json: Option<&str>,
    ) -> Result<Uuid, StoreError> {
        let json = serde_json::to_string(&self.project)?;
        let tx = self.conn.transaction()?;
        let active: Option<String> = tx
            .query_row("SELECT id FROM variant WHERE active = 1", [], |r| r.get(0))
            .optional()?;
        let id = if let Some(id) = active {
            tx.execute(
                "UPDATE variant SET project_json = ?1, figures_json = ?2,
                        updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                  WHERE id = ?3",
                params![json, figures_json, id],
            )?;
            Uuid::parse_str(&id).map_err(|e| StoreError::Corrupt(e.to_string()))?
        } else {
            let id = Uuid::now_v7();
            tx.execute(
                "INSERT INTO variant (id, ord, name, active, project_json, figures_json)
                 VALUES (?1, COALESCE((SELECT MAX(ord) + 1 FROM variant), 0), ?2, 1, ?3, ?4)",
                params![id.to_string(), checked_name(base_name)?, json, figures_json],
            )?;
            id
        };
        tx.commit()?;
        Ok(id)
    }

    /// Saves the active variant (see [`Self::save_active_variant`]), then makes a copy of
    /// the current state named `name` the active variant. The model is unchanged; the undo
    /// journal is cleared.
    ///
    /// # Errors
    /// Storage errors, `errors.variant.nameEmpty`.
    pub fn add_variant(
        &mut self,
        base_name: &str,
        figures_json: Option<&str>,
        name: &str,
    ) -> Result<Uuid, StoreError> {
        let name = checked_name(name)?;
        self.save_active_variant(base_name, figures_json)?;
        let json = serde_json::to_string(&self.project)?;
        let id = Uuid::now_v7();
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE variant SET active = 0 WHERE active = 1", [])?;
        tx.execute(
            "INSERT INTO variant (id, ord, name, active, project_json, figures_json)
             VALUES (?1, (SELECT MAX(ord) + 1 FROM variant), ?2, 1, ?3, ?4)",
            params![id.to_string(), name, json, figures_json],
        )?;
        tx.execute("DELETE FROM command_log", [])?;
        tx.commit()?;
        Ok(id)
    }

    /// Saves the active variant with `figures_json`, then loads variant `id` into the
    /// project tables and the model. The undo journal is cleared. Opening the active
    /// variant only saves it.
    ///
    /// # Errors
    /// `errors.variant.unknown`, a stored copy that no longer reads, storage errors (the
    /// model is unchanged then).
    pub fn open_variant(&mut self, id: Uuid, figures_json: Option<&str>) -> Result<(), StoreError> {
        let target: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT project_json, active FROM variant WHERE id = ?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (json, active) = target.ok_or_else(|| unknown(id))?;
        let current = serde_json::to_string(&self.project)?;
        if active == 1 {
            self.conn.execute(
                "UPDATE variant SET project_json = ?1, figures_json = ?2,
                        updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                  WHERE id = ?3",
                params![current, figures_json, id.to_string()],
            )?;
            return Ok(());
        }
        let project: Project = serde_json::from_str(&json)?;
        project.validate()?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE variant SET project_json = ?1, figures_json = ?2, active = 0,
                    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
              WHERE active = 1",
            params![current, figures_json],
        )?;
        tx.execute(
            "UPDATE variant SET active = 1 WHERE id = ?1",
            [id.to_string()],
        )?;
        // Buildings, faces, arrays and modules go with the project row (cascade).
        tx.execute("DELETE FROM project", [])?;
        insert_project(&tx, &project)?;
        tx.execute("DELETE FROM command_log", [])?;
        tx.commit()?;
        self.project = project;
        Ok(())
    }

    /// Renames variant `id`.
    ///
    /// # Errors
    /// `errors.variant.unknown`, `errors.variant.nameEmpty`, storage errors.
    pub fn rename_variant(&mut self, id: Uuid, name: &str) -> Result<(), StoreError> {
        let n = self.conn.execute(
            "UPDATE variant SET name = ?1 WHERE id = ?2",
            params![checked_name(name)?, id.to_string()],
        )?;
        if n == 0 {
            return Err(unknown(id));
        }
        Ok(())
    }

    /// Deletes variant `id`, which must not be the active one.
    ///
    /// # Errors
    /// `errors.variant.unknown`, `errors.variant.active`, storage errors.
    pub fn delete_variant(&mut self, id: Uuid) -> Result<(), StoreError> {
        let active: Option<i64> = self
            .conn
            .query_row(
                "SELECT active FROM variant WHERE id = ?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        match active {
            None => Err(unknown(id)),
            Some(1) => Err(StoreError::Command(CommandError::new(keys::VARIANT_ACTIVE))),
            Some(_) => {
                self.conn
                    .execute("DELETE FROM variant WHERE id = ?1", [id.to_string()])?;
                Ok(())
            }
        }
    }

    /// Replaces the stored figures of variant `id` (e.g. recomputed from its copy).
    ///
    /// # Errors
    /// `errors.variant.unknown`, storage errors.
    pub fn set_variant_figures(&mut self, id: Uuid, figures_json: &str) -> Result<(), StoreError> {
        let n = self.conn.execute(
            "UPDATE variant SET figures_json = ?1 WHERE id = ?2",
            params![figures_json, id.to_string()],
        )?;
        if n == 0 {
            return Err(unknown(id));
        }
        Ok(())
    }

    /// The stored copy of variant `id` (the active one is read from the model instead).
    ///
    /// # Errors
    /// `errors.variant.unknown`, a copy that no longer reads, storage errors.
    pub fn variant_project(&self, id: Uuid) -> Result<Project, StoreError> {
        let row: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT project_json, active FROM variant WHERE id = ?1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (json, active) = row.ok_or_else(|| unknown(id))?;
        if active == 1 {
            return Ok(self.project.clone());
        }
        Ok(serde_json::from_str(&json)?)
    }
}

#[cfg(test)]
mod tests {
    use pv_model::Command;

    use super::*;
    use crate::test_support::fixture_project;
    use crate::Author;

    fn open_fixture() -> (tempfile::TempDir, ProjectStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("v.pvproj");
        let store = ProjectStore::create(&path, fixture_project()).expect("create");
        (dir, store)
    }

    /// An edit of the open variant (its hand-typed inverter power).
    fn edit(store: &mut ProjectStore, ac_kw: f64) {
        let mut quick = store.project().quick.clone();
        quick.inverter_ac_kw = Some(ac_kw);
        store
            .apply(
                &Command::SetQuick {
                    quick: Box::new(quick),
                },
                Author::User,
            )
            .expect("apply");
    }

    fn ac(p: &Project) -> Option<f64> {
        p.quick.inverter_ac_kw
    }

    #[test]
    fn add_open_and_reopen_from_disk() {
        let (dir, mut store) = open_fixture();
        assert!(store.variants().unwrap().is_empty());
        let base = store
            .save_active_variant("Base", Some(r#"{"kwp":1}"#))
            .unwrap();
        let b = store
            .add_variant("Base", Some(r#"{"kwp":2}"#), "Est-ouest")
            .unwrap();
        let list = store.variants().unwrap();
        assert_eq!(list.len(), 2);
        assert!(!list[0].active && list[1].active && list[1].name == "Est-ouest");
        assert_eq!(store.history_state().unwrap(), (false, false));

        // Edit B, go back to the base: the tables hold the base again, B keeps its edit.
        edit(&mut store, 42.0);
        store.open_variant(base, Some(r#"{"kwp":3}"#)).unwrap();
        assert_ne!(ac(store.project()), Some(42.0));
        assert_eq!(ac(&store.variant_project(b).unwrap()), Some(42.0));
        assert_eq!(store.active_variant().unwrap(), Some(base));
        let figures = store.variants().unwrap()[1].figures_json.clone();
        assert_eq!(figures.as_deref(), Some(r#"{"kwp":3}"#));

        // Reopened from disk: the base, with the same tables.
        let path = dir.path().join("v.pvproj");
        let expected = store.project().clone();
        drop(store);
        let mut store = ProjectStore::open(&path).unwrap();
        assert_eq!(store.project(), &expected);
        store.open_variant(b, None).unwrap();
        assert_eq!(ac(store.project()), Some(42.0));
        drop(store);
        let store = ProjectStore::open(&path).unwrap();
        assert_eq!(ac(store.project()), Some(42.0));
    }

    #[test]
    fn rename_delete_and_errors() {
        let (_dir, mut store) = open_fixture();
        let base = store.save_active_variant("Base", None).unwrap();
        let b = store.add_variant("Base", None, "B").unwrap();
        let key = |e: StoreError| CommandError::from(e).key;
        assert_eq!(
            key(store.add_variant("Base", None, "  ").unwrap_err()),
            keys::VARIANT_NAME_EMPTY
        );
        assert_eq!(
            key(store.delete_variant(b).unwrap_err()),
            keys::VARIANT_ACTIVE
        );
        assert_eq!(
            key(store.open_variant(Uuid::nil(), None).unwrap_err()),
            keys::VARIANT_UNKNOWN
        );
        store.rename_variant(base, " Toiture sud ").unwrap();
        assert_eq!(store.variants().unwrap()[0].name, "Toiture sud");
        store.delete_variant(base).unwrap();
        assert_eq!(store.variants().unwrap().len(), 1);
    }
}
