# How to make a release

A release is made by the workflow `.github/workflows/release.yml`. A version tag starts it. The workflow builds the program on a clean Windows runner and makes a draft release on GitHub with these files:

- `Lacuna_<version>_x64-setup.exe`: the installer
- `Lacuna_<version>_x64-portable.zip`: the program and the license files
- `SHA256SUMS.txt`: the checksums of the two files

## Before a release

Look for a new version of the Claude Code adapter (`npm view @agentclientprotocol/claude-agent-acp version`). Lacuna starts a fixed version, which is in `CLAUDE_CODE_COMMAND` in `desktop/src-tauri/src/acp.rs`. To change it, change the constant, run the hand-run test `live_acp` (it uses the limits of the Claude plan, or costs money with API billing), and do a test of a permission request in the program.

Look for a new version of the Markdown parser (`npm view marked version`). Lacuna has a copy of the file `lib/marked.umd.js` of version 18.4.5 in `desktop/src/vendor/`, with no change. To change it, replace the file and its license, and run `node --test "tests/*.test.js"` in `desktop/`.

## Steps

1. Make a pull request with these two changes, and merge it:
   - The new version in `desktop/src-tauri/Cargo.toml`. Then run `cargo check` in `desktop/src-tauri`, which writes the version into `Cargo.lock`.
   - A section `## [X.Y.Z] - YYYY-MM-DD` in `CHANGELOG.md`, with the date of the release, and its link at the end of the file.
2. Make the tag on the merged `main` and push it. The tag is `v` and the version:

   ```
   git switch main
   git pull
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```

3. Wait for the workflow "Release" on the Actions page. It stops with an error if the tag is not equal to the version in `Cargo.toml`, or if `CHANGELOG.md` has no text for the version.
4. Open the draft on the Releases page. Read the notes, download the files and do a test of them.
5. Click **Publish release**.

## If something goes wrong

Do not publish a draft after you deleted its tag. GitHub then makes a new tag at the newest commit of `main`, but the files are from the old build.

- **A temporary failure**, for example a download error on the runner: open the workflow run and click **Re-run failed jobs**. Do not change the tag. The workflow replaces a draft from an earlier attempt.
- **An error in the code or in the workflow, or a draft with wrong files:**
  1. If the workflow run is still in progress, cancel it.
  2. Delete the draft, if there is one: `gh release delete vX.Y.Z --yes`
  3. Delete the tag: `git push origin --delete vX.Y.Z`, then `git tag -d vX.Y.Z`
  4. Correct the error with a pull request.
  5. Make the tag again, as in step 2 of the release steps.
- **An error in a release that is published:** do not move the tag. Make a new version.

## Test of the workflow

A pull request that changes `release.yml`, `tauri.conf.json`, `Cargo.toml` or `Cargo.lock` runs the build job of the workflow, without a release. The files are an artifact of that run, with the name `release-files`.
