# GitOne

Ứng dụng quản lý Git cho desktop, viết bằng Rust với [GPUI](https://gpui.rs) (framework giao diện tăng tốc GPU của Zed). Chạy trên **Windows** và **Linux** (X11 và Wayland).

![Log](docs/screenshots/log.png)

## Tính năng

| Màn hình | Chức năng |
|---|---|
| **Log** | Đồ thị nhánh (graph), lọc theo nhánh / tác giả / thời gian / đường dẫn, tìm theo nội dung hoặc hash. Click chuột phải vào commit để Cherry-Pick, Revert, Edit Message, Interactive Rebase từ đây, Checkout, tạo nhánh/tag, Reset (soft/mixed/hard). |
| **Commit** | Danh sách file thay đổi có checkbox, diff side-by-side hoặc unified so với HEAD, bỏ qua khoảng trắng, Amend, Commit và Commit + Push, Rollback file. |
| **Stash & Shelf** | Stash: apply / pop / drop / unstash as branch, reinstate index. Shelf: lưu thay đổi thành “commit tạm” (patch trong `.git/gitone/shelf`) độc lập với nhánh. |
| **Rebase** | Interactive rebase trực quan: pick / reword / edit / squash / fixup / drop, di chuyển commit, xem trước kết quả, sửa message ngay trong dòng. |
| **Merge** | Chọn nhánh, tùy chọn `--no-ff`, `--ff-only`, `--squash`, `--no-commit`, `--no-verify`, xem trước các commit sẽ vào và cảnh báo file có thể xung đột. |
| **Conflicts** | Giải quyết xung đột 3 cột (Yours / Result / Theirs), nút `»` `«`, Accept both, Accept Yours/Theirs cho cả file, tự áp dụng các khối không xung đột, Continue / Abort merge, rebase, cherry-pick. |
| **Settings** | Cấu hình git riêng của project (`git config --local`, ghi vào `.git/config`): identity (`user.name`, `user.email`, `user.signingkey`); các tùy chọn hay dùng như `core.autocrlf`, `pull.rebase`, `pull.ff`, `merge.ff`, `push.default`, `push.autoSetupRemote`, `fetch.prune`, `rebase.autoStash`, `rebase.updateRefs`, `commit.gpgsign`… kèm giá trị global đang được kế thừa; thêm / sửa / xóa remote; bảng toàn bộ entry local với Edit / Unset / Add entry. Chọn font giao diện (JetBrains Mono hoặc Inter). |
| **Branches** | Popup nhánh trên thanh tiêu đề (tìm kiếm, gần đây, local, remote) với menu con: Checkout, New Branch, Checkout and Rebase, Compare, Diff với working tree, Rebase/Merge, Push, Rename, Delete. Trang quản lý nhánh và tag. |

Giao diện dùng font **JetBrains Mono** (nhúng sẵn Regular / Medium / SemiBold / Bold, giấy phép OFL); có thể đổi sang Inter trong Settings → Appearance.

Pull / Push / Fetch chạy nền, không khóa giao diện. Ô nhập văn bản hỗ trợ IME (gõ tiếng Việt bằng Unikey, ibus-bamboo, fcitx).

<p>
<img src="docs/screenshots/commit.png" width="49%"> <img src="docs/screenshots/rebase.png" width="49%">
<img src="docs/screenshots/conflicts.png" width="49%"> <img src="docs/screenshots/branches.png" width="49%">
<img src="docs/screenshots/stash.png" width="49%"> <img src="docs/screenshots/merge.png" width="49%">
<img src="docs/screenshots/settings.png" width="49%">
</p>

## Tải về

Bản build sẵn cho Linux và Windows có ở trang [Releases](https://github.com/kientrung0412/GitOne/releases). Giải nén rồi chạy `gitone` / `gitone.exe` (cần có `git` trong `PATH`).

Phát hành bản mới: đổi `version` trong `Cargo.toml`, rồi đẩy tag `vX.Y.Z`; workflow sẽ build và tạo GitHub Release.

## Build từ mã nguồn

### Yêu cầu

- Rust 1.85 trở lên (`rustup`)
- `git` có trong `PATH` (GitOne gọi git CLI nên dùng đúng cấu hình, hook và credential helper của bạn)

#### Linux

Cần driver hỗ trợ Vulkan và các thư viện phát triển:

```bash
sudo apt install libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libvulkan-dev libfontconfig-dev libfreetype-dev pkg-config
```

Fedora: `sudo dnf install libxkbcommon-devel libxkbcommon-x11-devel wayland-devel libxcb-devel vulkan-loader-devel fontconfig-devel freetype-devel`

#### Windows

- Visual Studio Build Tools với “Desktop development with C++” (MSVC + Windows SDK).
- Bản release biên dịch shader bằng `fxc.exe` của Windows SDK; nếu không tự tìm thấy, đặt biến `GPUI_FXC_PATH` trỏ tới `fxc.exe`.
- Git for Windows.

## Build và chạy

```bash
cargo run --release
```

Mở thẳng một repository:

```bash
cargo run --release -- /đường/dẫn/tới/repo
```

File chạy nằm ở `target/release/gitone` (Linux) hoặc `target\release\gitone.exe` (Windows). Workflow `.github/workflows/build.yml` build sẵn cho cả hai hệ điều hành trên GitHub Actions.

> `Cargo.lock` được ghim theo bản lock của GPUI 0.2.2; hãy build với `--locked` để tránh lỗi phụ thuộc (ví dụ `libc` mới hơn làm hỏng crate `xattr`).

## Phím tắt

| Phím | Tác dụng |
|---|---|
| `Ctrl+1` … `Ctrl+8` | Chuyển tab Log, Commit, Stash, Rebase, Merge, Conflicts, Branches, Settings |
| `Ctrl+,` | Mở Settings |
| `Ctrl+Enter` | Commit (trong ô commit message) |
| `F5` / `Ctrl+R` | Tải lại trạng thái repository |
| `Ctrl+Shift+F` | Fetch tất cả remote |
| `Ctrl+O` | Mở repository |
| `↑` `↓` | Di chuyển trong danh sách commit |
| `Esc` | Đóng menu / hộp thoại |

## Cấu trúc mã nguồn

```
src/
  main.rs         khởi tạo ứng dụng, font nhúng, chế độ --sequence-editor cho rebase
  app.rs          trạng thái Workspace, nạp dữ liệu nền, thao tác git, thanh trên/dưới, menu, hộp thoại
  git.rs          lớp gọi git CLI (log, status, stash, shelf, rebase, reword…)
  graph.rs        phân làn cho đồ thị commit
  diff.rs         phân tích unified diff thành dòng side-by-side / unified
  conflict.rs     mô hình xung đột 3 chiều (từ git merge-file --diff3)
  text_input.rs   ô nhập văn bản một/nhiều dòng có hỗ trợ IME
  theme.rs, ui.rs màu sắc, icon, nút và widget dùng chung
  views/          các màn hình: log, commit, stash, rebase, merge, conflicts, branches, settings, diff_view
```

Interactive rebase hoạt động bằng cách đặt `GIT_SEQUENCE_EDITOR` trỏ lại chính file chạy GitOne ở chế độ `--sequence-editor`, chép todo đã soạn vào file của git. Cách này chạy được cả trên Windows (qua `sh` đi kèm Git for Windows) lẫn Linux.

## Giấy phép

Mã nguồn: MIT. Font nhúng Inter và JetBrains Mono theo SIL Open Font License 1.1 (xem `assets/fonts/`).
