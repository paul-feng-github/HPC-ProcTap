# Syncing between CitC and Local Git Repository

Because the Docker daemon cannot bind-mount files residing in Google3 CitC (due to FUSE filesystem limitations), you must maintain two identical copies of the codebase:
1. **The CitC Workspace:** `/google/src/cloud/paulfeng/ProcTap/google3/experimental/users/paulfeng/platform-readiness/procTap/hpc-proctap-mvp/`
2. **The Local Git Repo / Build Directory:** `/usr/local/google/home/paulfeng/hpc-proctap-mvp/`

Follow this process to keep both environments perfectly in sync and commit your changes safely.

---

## 1. Syncing Changes FROM CitC TO Local Git
If you modified code in your Google3 CitC workspace and want to build the Docker image or commit the changes to your local Git repository, execute the following `rsync` command:

```bash
# Sync from CitC to Local Git
# The --exclude prevents copying massive build artifacts and overwriting local git history
rsync -av --exclude='target/' --exclude='.git/' \
  /google/src/cloud/paulfeng/ProcTap/google3/experimental/users/paulfeng/platform-readiness/procTap/hpc-proctap-mvp/ \
  /usr/local/google/home/paulfeng/hpc-proctap-mvp/
```

After syncing, you can commit the changes. **CRITICAL:** Always ensure your changes are squashed into a **single, comprehensive commit** with a detailed commit message that outlines all the architectural changes.

```bash
cd /usr/local/google/home/paulfeng/hpc-proctap-mvp/
git status
git add -A

# If creating a new commit:
git commit -m "feat: comprehensive message summarizing all changes"

# Or if updating an existing commit to keep history clean (squashing):
git commit --amend
```

---

## 2. Syncing Changes FROM Local Git TO CitC
If you made changes directly in the local Git repository (e.g., tweaking `Cargo.toml` or `native.rs` to fix a Docker build error) and want to save them back to your Google3 workspace:

```bash
# Sync from Local Git back to CitC
rsync -av --exclude='target/' --exclude='.git/' \
  /usr/local/google/home/paulfeng/hpc-proctap-mvp/ \
  /google/src/cloud/paulfeng/ProcTap/google3/experimental/users/paulfeng/platform-readiness/procTap/hpc-proctap-mvp/
```

---

## Important Architectural Notes
- **Bazel BUILD vs Cargo.toml:** The CitC workspace relies on Bazel (`BUILD`), while the local Docker build relies on Cargo (`Cargo.toml`). If you add a dependency locally to `Cargo.toml`, you MUST also manually add the equivalent `//third_party/rust/...` dependency to the `BUILD` file, or else Google3 presubmits will fail.
- **Untracked Binaries:** Never commit cross-compiled binaries (`hpc-stacktap-arm64`, `py-spy`, `*.tar`) to Git or CitC. Ensure they remain covered by your `.gitignore`.
