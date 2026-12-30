//! Copies of the app released before the repository was renamed ask its old address for
//! releases and updates, and GitHub redirects them (see "Updates across the rename" in
//! `docs/releasing.md`). These tests check that both HTTP clients those copies use follow the
//! redirects, against a stand-in for GitHub on this machine: the release notice's
//! [`GithubReleases`], and `cargo-packager-updater`'s check and download, signature included.

use std::collections::HashMap;

use cargo_packager_updater::semver::Version;
use cargo_packager_updater::url::Url;
use cargo_packager_updater::{Config, UpdaterBuilder};

use crate::github_stand_in::{Answer, StandIn, manifest};
use crate::releases::{GithubReleases, Release, ReleaseFeed as _};

/// The public half of a key made for these tests with `cargo packager signer generate`, and
/// the signature `cargo packager signer sign` made of [`PACKAGE`] with its private half, which
/// was thrown away. Not the release key.
const TEST_PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDFFRTgyRTBEOTdDMzhGNUIKUldSYmo4T1hEUzdvSGdzUjUvdlRZM0FpWFlmZU5ncmR1aUU0SysxMXpaTUNSbXpTb3VJa2hXUlAK";
const PACKAGE_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIGNhcmdvLXBhY2thZ2VyIHNlY3JldCBrZXkKUlVSYmo4T1hEUzdvSHFmZElPYmdObTVPVHNWM1BkWE16dDNjcDVPaktxQ01ZQ01SOWdKbmNYL05nQWxEMkhKRjFwbjUxMStFaVZRS25vT3pVdUhSTHVvSjRHSFVpQWxFSUFjPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkzMjA1ODYxCWZpbGU6cGFja2FnZS5iaW4KQ3RhcmhORWs5SXVENmdsTUxWOWNzY0tzRTJOQWl4K1pDUkVGQmxNeWNlVTJGd2FJTDdOOURNdklydTJYc0s2cXhWdW9wMVRHTno0TFdJZE1kdGdmRFE9PQo=";
const PACKAGE: &[u8] = b"Not a real update package: a fixture for the redirect tests.\n";

#[test]
fn the_release_notice_follows_the_api_redirect() {
    let github = StandIn::bind();
    let old_address = github.url("/repos/navasvarela/dbdesk/releases/latest");
    github.serve(HashMap::from([
        (
            "/repos/navasvarela/dbdesk/releases/latest",
            Answer::Redirect("301 Moved Permanently", "/repositories/42/releases/latest"),
        ),
        (
            "/repositories/42/releases/latest",
            Answer::Body(
                br#"{"tag_name": "v0.13.0", "html_url": "https://example.com/v0.13.0"}"#.to_vec(),
            ),
        ),
    ]));

    let latest = GithubReleases::at(old_address, "test").latest().unwrap();

    assert_eq!(
        latest,
        Release {
            tag: "v0.13.0".to_owned(),
            page: "https://example.com/v0.13.0".to_owned(),
        }
    );
}

#[test]
fn the_updater_follows_the_redirects_to_the_manifest_and_the_package() {
    for (served, verifies) in [(PACKAGE.to_vec(), true), (b"tampered".to_vec(), false)] {
        let github = StandIn::bind();
        let old_manifest = github.url("/navasvarela/dbdesk/releases/latest/download/latest.json");
        let old_package = github.url("/navasvarela/dbdesk/releases/download/v0.13.0/package");
        let manifest = manifest("0.13.0", &old_package, PACKAGE_SIGNATURE);
        github.serve(HashMap::from([
            (
                "/navasvarela/dbdesk/releases/latest/download/latest.json",
                Answer::Redirect(
                    "301 Moved Permanently",
                    "/navasvarela/dbrover/releases/latest/download/latest.json",
                ),
            ),
            (
                "/navasvarela/dbrover/releases/latest/download/latest.json",
                Answer::Redirect("302 Found", "/assets/latest.json"),
            ),
            ("/assets/latest.json", Answer::Body(manifest.into_bytes())),
            (
                "/navasvarela/dbdesk/releases/download/v0.13.0/package",
                Answer::Redirect(
                    "301 Moved Permanently",
                    "/navasvarela/dbrover/releases/download/v0.13.0/package",
                ),
            ),
            (
                "/navasvarela/dbrover/releases/download/v0.13.0/package",
                Answer::Redirect("302 Found", "/assets/package"),
            ),
            ("/assets/package", Answer::Body(served)),
        ]));
        let config = Config {
            endpoints: vec![Url::parse(&old_manifest).unwrap()],
            pubkey: TEST_PUBLIC_KEY.to_owned(),
            windows: None,
        };

        let update = UpdaterBuilder::new(Version::new(0, 12, 0), config)
            .build()
            .unwrap()
            .check()
            .unwrap()
            .expect("0.13.0 is newer");
        let downloaded = update.download();

        assert_eq!(update.version, "0.13.0");
        if verifies {
            assert_eq!(downloaded.unwrap(), PACKAGE);
        } else {
            assert!(downloaded.is_err(), "a package with another signature");
        }
    }
}
