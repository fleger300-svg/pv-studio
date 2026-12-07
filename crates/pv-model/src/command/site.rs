//! Commands built from the project's location.

use super::Command;
use crate::project::Project;
use crate::weather::ProjectSite;

/// Sets the project's location and weather to `site`, and copies its terrain altitude into
/// the SIA site data of every building that has some (their snow load depends on it), as
/// one command (one undo step). Buildings without site data are left alone: their wind
/// pressure q_p0 is still to be entered, and the panel then starts from the location's
/// altitude.
#[must_use]
pub fn locate(project: &Project, site: ProjectSite) -> Command {
    let altitude = site.location.as_ref().map(|l| l.altitude_m);
    let set_site = Command::SetSite {
        site: Box::new(site),
    };
    let Some(altitude) = altitude else {
        return set_site;
    };
    let mut commands = vec![set_site];
    for b in &project.buildings {
        let Some(params) = &b.site else { continue };
        if params.altitude_m == altitude {
            continue;
        }
        let mut building = b.clone();
        if let Some(p) = building.site.as_mut() {
            p.altitude_m = altitude;
        }
        commands.push(Command::UpsertBuilding {
            building: Box::new(building),
            at: None,
        });
    }
    if commands.len() == 1 {
        commands.pop().unwrap_or(Command::Batch {
            commands: Vec::new(),
        })
    } else {
        Command::Batch { commands }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::fixtures::small_project;
    use crate::site::SiteParams;
    use crate::weather::GeoLocation;

    fn site_at(altitude_m: f64) -> ProjectSite {
        ProjectSite {
            location: Some(GeoLocation {
                label: "Somewhere".into(),
                lat_deg: 46.5,
                lon_deg: 6.6,
                east_m: 2_538_000.0,
                north_m: 1_152_000.0,
                altitude_m,
            }),
            ..ProjectSite::default()
        }
    }

    #[test]
    fn copies_altitude_into_buildings_with_site_data() {
        let mut p = small_project();
        p.buildings[0].site = Some(SiteParams::new(400.0, 0.9));
        let mut second = p.buildings[0].clone();
        second.id = crate::ids::BuildingId::new();
        second.site = None;
        p.buildings.push(second);
        let cmd = locate(&p, site_at(1196.4));
        cmd.apply(&mut p).expect("apply");
        let s = p.buildings[0].site.as_ref().expect("site");
        assert!((s.altitude_m - 1196.4).abs() < 1e-9);
        assert!((s.wind_reference_pressure_kn_m2 - 0.9).abs() < 1e-9);
        assert!(
            p.buildings[1].site.is_none(),
            "no q_p0 yet: left for the user"
        );
        assert!(p.site.location.is_some());
        // Building order is kept.
        assert_eq!(p.buildings[0].name, "B1");
    }

    #[test]
    fn plain_set_site_when_nothing_to_copy() {
        let p = small_project();
        assert!(matches!(
            locate(&p, site_at(500.0)),
            Command::SetSite { .. }
        ));
        assert!(matches!(
            locate(&p, ProjectSite::default()),
            Command::SetSite { .. }
        ));
    }
}
