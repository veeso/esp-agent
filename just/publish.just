# Publish a crate to crates.io.
# Verify on this computer: the workspace defaults to a chip target without `std`, which the model packer needs.
[group('publish')]
publish args="":
  {{ host_cargo }} publish --locked --target host-tuple {{ args }}

# List files included in the packaged crate.
[group('publish')]
package_list args="":
  cargo package --list --exclude-lockfile {{ args }}
