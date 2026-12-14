//! Base catalogue ([`pv_model::component::presets`]), added to every library on open.
//!
//! Missing components are added, and a base component nobody has touched since it was seeded
//! follows the base catalogue (e.g. D-Dome gained its rails); one the user has edited (or
//! archived) keeps the user's revision. The datasheet catalogue follows the same rule. Base
//! components carry no prices.

use pv_model::component::presets;

use crate::{ChangeAuthor, LibraryError, LibraryStore};

impl LibraryStore {
    /// Adds the base components missing from the library and brings the untouched ones up to
    /// date; returns how many were added or updated.
    ///
    /// # Errors
    /// A database failure, or an invalid preset (a bug: presets are tested).
    pub fn seed(&mut self) -> Result<usize, LibraryError> {
        let mut added = 0;
        // Parts come before the systems that refer to them.
        for mut component in presets::all() {
            match self.get(component.id)? {
                None => {
                    self.create(component, ChangeAuthor::Seed, "base catalogue")?;
                    added += 1;
                }
                Some(current) if !current.archived => {
                    let untouched = self
                        .revisions(component.id)?
                        .iter()
                        .all(|r| r.author == ChangeAuthor::Seed);
                    component.revision = current.component.revision;
                    if untouched && component != current.component {
                        self.update(component, ChangeAuthor::Seed, "base catalogue update")?;
                        added += 1;
                    }
                }
                Some(_) => {}
            }
        }
        // Datasheet catalogue: unverified until the user reviews each entry.
        // Systems last: they refer to parts that must exist first.
        let mut catalogue = crate::catalog::components()?;
        catalogue.sort_by_key(|c| matches!(c.spec, pv_model::ComponentSpec::MountingSystem(_)));
        for mut component in catalogue {
            match self.get(component.id)? {
                None => {
                    self.create(component, ChangeAuthor::Import, "datasheet catalogue")?;
                    added += 1;
                }
                // Same rule as the base: an entry nobody has touched follows the catalogue
                // (e.g. the hook systems gained their coverings).
                Some(current) if !current.archived => {
                    let untouched = self
                        .revisions(component.id)?
                        .iter()
                        .all(|r| r.author == ChangeAuthor::Import);
                    component.revision = current.component.revision;
                    if untouched && component != current.component {
                        self.update(
                            component,
                            ChangeAuthor::Import,
                            "datasheet catalogue update",
                        )?;
                        added += 1;
                    }
                }
                Some(_) => {}
            }
        }
        Ok(added)
    }
}
