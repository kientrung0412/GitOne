# GitOne

Ứng dụng quản lý Git cho desktop, viết bằng Rust với [GPUI](https://gpui.rs) (framework giao diện tăng tốc GPU của Zed). Chạy trên **Windows** và **Linux** (X11 và Wayland).

![Log](docs/screenshots/log.png)

## Tính năng

| Màn hình | Chức năng |
|---|---|
| **Log** | Đồ thị nhánh (graph), lọc theo nhánh / tác giả / thời gian / đường dẫn, tìm theo nội dung hoặc hash. Click chuột phải vào commit để Cherry-Pick, Revert, Edit Message, Interactive Rebase từ đây, **Drop Commit** (xóa commit, các commit sau được giữ lại), Checkout, tạo nhánh/tag, Reset (soft/mixed/hard). **Chọn nhiều commit** bằng `Ctrl+click`, `Shift+click`, `Shift+↑↓` hoặc `Ctrl+A` rồi Cherry-Pick / Revert / **Squash** / **Drop** / copy hash cùng lúc. Thay đổi chưa commit được tự stash và khôi phục. Nhãn nhánh và tag có **màu theo loại** (kèm icon), dùng thống nhất ở Log, sidebar, popup nhánh và trang Branches: nhánh hiện tại (HEAD) xanh lá, nhánh local xanh dương, nhánh remote tím, tag vàng. |
| **Commit** | Danh sách file thay đổi dạng **cây thư mục** (gộp thư mục chỉ có một con, checkbox cho cả thư mục, mở/thu tất cả, ô lọc file, chuyển về danh sách phẳng), có checkbox, diff side-by-side hoặc unified so với HEAD, bỏ qua khoảng trắng, Amend, Commit và Commit + Push, Rollback file. File bị di chuyển (ví dụ sau `git reset` một commit đổi chỗ file) được ghép thành **một dòng Moved** (màu tím, kèm `← thư mục cũ`) thay vì một file xóa + một file mới; commit sẽ ghi nhận là rename. |
| **Commit message** | Gợi ý khi gõ: loại commit (`feat:`, `fix:`, `refactor:`…) ở đầu dòng tiêu đề; **tên file / đường dẫn** của các file thay đổi (gõ `Auth` → `AuthController`, `AuthController.kt`); từ hay dùng trong lịch sử commit của repo; từ vựng commit/lập trình và **từ điển tiếng Anh** (~274 000 từ). `Tab` chèn gợi ý, `↑` `↓` rồi `Enter` để chọn, `Ctrl+Space` mở thêm **snippet**: danh sách file sẽ commit (mỗi dòng `- path`) hoặc tên file cách nhau bởi dấu phẩy. **Kiểm tra chính tả**: từ sai gạch dưới lượn sóng đỏ, chuột phải (hoặc `Ctrl+Space`) để xem từ đúng hoặc *Add to dictionary* (lưu ở `dictionary.txt` cạnh `settings.json`). Tên file, định danh `camelCase`/`snake_case` và đoạn trong dấu `` ` `` không bị đánh dấu. |
| **Diff** | Tô màu cú pháp theo loại file (Java, Kotlin, C/C++, AIDL, Android.bp, Makefile, Python, Rust, Go, JS/TS, XML, JSON, YAML, Shell…). Tìm kiếm trong file (`Ctrl+F`, `F3` / `Shift+F3`). Rollback từng khối (nút ↺) hoặc từng dòng (chuột phải → *Rollback line*). Sửa trực tiếp: nhấp đúp vào dòng bên phải để sửa, `Enter` lưu, `Esc` hủy; chuột phải để chèn / xóa dòng. Nút ⧉ mở diff thành **cửa sổ riêng** có thể kéo giãn, đặt sang màn hình khác. |
| **Kiểm tra cú pháp** | Kiểm tra nhanh cú pháp các file thay đổi (chạy nền, vài ms mỗi file): Kotlin, Java, Python, Rust, Go, JS/TS, JSON, YAML, XML, Shell dùng grammar tree-sitter; C/C++, Android.bp, AIDL, Gradle, proto… kiểm tra cặp ngoặc (hiểu `#if/#else/#endif`, bỏ qua chuỗi và comment). File có lỗi hiện huy hiệu ⚠ trong danh sách Commit; màn diff tô đỏ số dòng, ghi lỗi cuối dòng và có nút chuyển qua từng lỗi. `Ctrl+Alt+C` (hoặc nút `{✓}`) liệt kê mọi lỗi, nhấp để nhảy tới dòng. Khi bấm Commit, các file đã tick được kiểm tra trước; nếu có lỗi sẽ hiện danh sách với *Fix First* / *Commit Anyway* (tắt bằng ô *Check syntax*). Lỗi đã có sẵn trong HEAD không bị báo lại. Dòng lệnh: `gitone --check-syntax FILE...` (in `file:dòng:cột: lỗi`, mã thoát 1 nếu có lỗi), dùng được cho git hook. |
| **Terminal** | Terminal tích hợp ở cạnh dưới (`` Ctrl+` `` hoặc nút *Terminal* ở thanh trạng thái), mở sẵn tại thư mục repository: bash/`$SHELL` trên Linux, PowerShell trên Windows. Hỗ trợ màu 256/truecolor, chương trình toàn màn hình (vim, less, htop), cuộn lại 10 000 dòng, chọn bằng chuột, `Ctrl+Shift+C` / `Ctrl+Shift+V`, chuột phải để sao chép/dán. |
| **Stash & Shelf** | Stash: apply / pop / drop / unstash as branch, reinstate index. Shelf: lưu thay đổi thành “commit tạm” (patch trong `.git/gitone/shelf`) độc lập với nhánh. |
| **Rebase** | Interactive rebase trực quan: pick / reword / edit / squash / fixup / drop, di chuyển commit, xem trước kết quả, sửa message ngay trong dòng. |
| **Merge** | Chọn nhánh, tùy chọn `--no-ff`, `--ff-only`, `--squash`, `--no-commit`, `--no-verify`, xem trước các commit sẽ vào và cảnh báo file có thể xung đột. |
| **Conflicts** | Giải quyết xung đột 3 cột (Yours / Result / Theirs), nút `»` `«`, Accept both, Accept Yours/Theirs cho cả file, tự áp dụng các khối không xung đột, Continue / Abort merge, rebase, cherry-pick. |
| **Settings** | Cấu hình git riêng của project (`git config --local`, ghi vào `.git/config`): identity (`user.name`, `user.email`, `user.signingkey`); các tùy chọn hay dùng như `core.autocrlf`, `pull.rebase`, `pull.ff`, `merge.ff`, `push.default`, `push.autoSetupRemote`, `fetch.prune`, `rebase.autoStash`, `rebase.updateRefs`, `commit.gpgsign`… kèm giá trị global đang được kế thừa; thêm / sửa / xóa remote; bảng toàn bộ entry local với Edit / Unset / Add entry. Chọn font giao diện (JetBrains Mono hoặc Inter). |
| **Branches** | Nhánh được **nhóm theo tiền tố** (`feature/`, `bugfix/`…) và **theo mã task ở đầu tên** (`PROJ-123-login`, `PROJ-123-tests` → nhóm `#PROJ-123`) ở trang Branches, sidebar Log và popup nhánh; có nút chuyển về danh sách phẳng. Popup nhánh trên thanh tiêu đề (tìm kiếm, gần đây, local, remote) với menu con: Checkout, New Branch, Checkout and Rebase, Compare, Diff với working tree, Rebase/Merge, Push, Rename, Delete. Trang quản lý nhánh và tag. **Smart Checkout** (như Android Studio): khi checkout bị git từ chối vì thay đổi local sẽ bị ghi đè, GitOne liệt kê các file đó và cho chọn *Smart Checkout* (tự stash, checkout rồi unstash; nếu xung đột thì mở màn Conflicts và giữ stash), *Force Checkout* (bỏ thay đổi) hoặc *Don't Checkout*. |

Giao diện dùng font **JetBrains Mono** (nhúng sẵn Regular / Medium / SemiBold / Bold, giấy phép OFL); có thể đổi sang Inter trong Settings → Appearance.

Các vách ngăn (danh sách file, ô commit message, sidebar và panel chi tiết của Log, terminal) kéo được bằng chuột; kích thước được lưu lại.

**Repository rất lớn (AOSP…)**: log được đọc dạng luồng từ `git log` (nạp 1 500 commit đầu rồi thêm dần khi cuộn), đồ thị tính tăng dần; repo trên 300 000 object bỏ `--date-order` để mở tức thì; chi tiết commit và “In branches” tải nền; danh sách nhánh/tag và status được giới hạn để giao diện không bị chậm. Settings → Performance có nút ghi `commit-graph` (`git commit-graph write --reachable --changed-paths`) giúp log, lọc theo đường dẫn và tìm nhánh chứa commit nhanh hơn nhiều.

Ngoài ra, cho repo cực lớn:

- **Settings → Performance**: bật/tắt `core.fsmonitor` (daemon có sẵn của git trên Windows/macOS; trên Linux dùng **Watchman**), `core.untrackedCache` và `feature.manyFiles` (index phiên bản 4) cho riêng repo; nút *Measure* đo thời gian `git status` trước và sau khi đổi.
- **Watchman trên Linux**: git chưa có fsmonitor dựng sẵn cho Linux, nên GitOne tự làm hook: `core.fsmonitor = '<đường dẫn gitone>' --fsmonitor-watchman`. Khi git chạy `status`, hook hỏi Watchman những file nào đã đổi kể từ lần trước (giao thức hook phiên bản 2), thay vì đọc lại toàn bộ cây thư mục. Không cần Perl hay script mẫu của git. Cài Watchman (`sudo apt install watchman`, `sudo dnf install watchman`…) rồi bấm *Turn on*. Hook dùng chung cho cả `git` trong terminal. Nếu GitOne bị chuyển chỗ hoặc cập nhật sang đường dẫn khác, hook được sửa tự động khi mở repo; trong lúc hook lỗi, git tự quét như bình thường. Đáng bật từ khoảng 100 000 file trở lên (AOSP); với repo nhỏ mỗi lần gọi tốn thêm vài ms.
- GitOne cho `git status` nền ghi lại index khoảng 20 giây một lần khi các tuỳ chọn trên đang bật, để token fsmonitor và untracked cache luôn mới (các lần đọc khác không giữ `index.lock`).
- **File chưa theo dõi theo thư mục**: với index trên 16 MB (hoặc chọn *Folders*), thư mục mới hiện thành một dòng (`git status -unormal`) thay vì liệt kê hàng nghìn file; bấm nút ☰ trên dòng hoặc chuột phải → *List Files in Folder* để mở, *Group as Folder* để gộp lại.
- **Commit/rollback nhiều file**: danh sách dài được truyền qua `--pathspec-from-file` nên không vướng giới hạn độ dài dòng lệnh (khoảng 32 000 ký tự trên Windows).
- **Checkout có cảnh báo và tiến độ**: trước khi checkout, GitOne đếm số file sẽ bị ghi lại; trên 5 000 file sẽ hỏi trước. Checkout, pull, fetch, push hiện tiến độ của git (ví dụ `Updating files: 45%`) cùng thanh tiến trình ở thanh trạng thái.
- **Icon** cho mọi thao tác: tab, nút và menu chuột phải.

Pull / Push / Fetch chạy nền, không khóa giao diện. Ô nhập văn bản hỗ trợ IME (gõ tiếng Việt bằng Unikey, ibus-bamboo, fcitx).

<p>
<img src="docs/screenshots/commit.png" width="49%"> <img src="docs/screenshots/rebase.png" width="49%">
<img src="docs/screenshots/conflicts.png" width="49%"> <img src="docs/screenshots/branches.png" width="49%">
<img src="docs/screenshots/stash.png" width="49%"> <img src="docs/screenshots/merge.png" width="49%">
<img src="docs/screenshots/settings.png" width="49%"> <img src="docs/screenshots/terminal.png" width="49%">
<img src="docs/screenshots/completion.png" width="49%">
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

Nhấn `F1` (hoặc `Ctrl+/`) trong ứng dụng để xem toàn bộ danh sách.

| Phím | Tác dụng |
|---|---|
| `Ctrl+1` … `Ctrl+8` | Chuyển tab Log, Commit, Stash, Rebase, Merge, Conflicts, Branches, Settings |
| `Ctrl+K` | Màn Commit, con trỏ ở ô message |
| `Ctrl+Shift+K` | Push |
| `Ctrl+T` | Pull |
| `Ctrl+Shift+F` | Fetch tất cả remote |
| `F5` / `Ctrl+R` | Tải lại trạng thái repository |
| `Ctrl+B` | Popup nhánh |
| `Ctrl+Shift+N` | Tạo nhánh mới |
| `Ctrl+Alt+S` | Stash thay đổi |
| `Ctrl+F` | Tìm commit / lọc file / lọc nhánh (trong diff: tìm trong file) |
| `` Ctrl+` `` | Mở / ẩn terminal |
| `Ctrl+Alt+C` | Kiểm tra cú pháp các file thay đổi |
| `Ctrl+O` | Mở repository |
| `Esc` | Đóng menu / hộp thoại, bỏ chọn nhiều commit |
| **Log** | |
| `↑` `↓` / `J` `K`, `Home` `End` | Di chuyển trong danh sách commit |
| `Shift+↑↓`, `Shift+click`, `Ctrl+click`, `Ctrl+A` | Chọn nhiều commit |
| `Enter` / `Ctrl+D` | Xem diff của commit |
| `Ctrl+Shift+C` | Copy hash các commit đã chọn |
| `Ctrl+Shift+S` | Squash các commit đã chọn |
| `Delete` | Drop (xóa) các commit đã chọn |
| **Commit** | |
| `↑` `↓`, `Space` | Chọn file, tick / bỏ tick |
| `Enter` / `Ctrl+D` | Mở diff của file thành cửa sổ riêng |
| `Delete` / `Ctrl+Alt+Z` | Rollback các file đã tick |
| `Ctrl+Enter` | Commit |
| `Tab` / `Ctrl+Space` | Chèn / mở gợi ý trong commit message |
| **Diff** | |
| `Ctrl+F`, `F3`, `Shift+F3` | Tìm trong diff, kết quả sau / trước |
| Nhấp đúp dòng diff | Sửa dòng trực tiếp (`Enter` lưu, `Esc` hủy) |

## Cấu trúc mã nguồn

```
src/
  main.rs         khởi tạo ứng dụng, font nhúng, chế độ --sequence-editor cho rebase
  app.rs          trạng thái Workspace, nạp dữ liệu nền, thao tác git, thanh trên/dưới, menu, hộp thoại
  git.rs          lớp gọi git CLI (log, status, stash, shelf, rebase, reword…)
  graph.rs        phân làn cho đồ thị commit
  diff.rs         phân tích unified diff thành dòng side-by-side / unified
  highlight.rs    tô màu cú pháp theo loại file
  completion.rs   gợi ý từ, snippet tên file và kiểm tra chính tả cho commit message
  tree.rs         dựng cây thư mục / nhóm nhánh theo tiền tố và mã task
  text_file.rs    đọc/ghi file giữ nguyên kiểu xuống dòng, rollback và sửa từng dòng
  conflict.rs     mô hình xung đột 3 chiều (từ git merge-file --diff3)
  text_input.rs   ô nhập văn bản một/nhiều dòng có hỗ trợ IME
  theme.rs, ui.rs màu sắc, icon, nút và widget dùng chung
  views/          các màn hình: log, commit, stash, rebase, merge, conflicts, branches, settings, diff_view,
                  diff_pane (diff có tìm kiếm/sửa/rollback, dùng được như cửa sổ riêng), terminal
```

Interactive rebase hoạt động bằng cách đặt `GIT_SEQUENCE_EDITOR` trỏ lại chính file chạy GitOne ở chế độ `--sequence-editor`, chép todo đã soạn vào file của git. Cách này chạy được cả trên Windows (qua `sh` đi kèm Git for Windows) lẫn Linux.

## Giấy phép

Từ điển tiếng Anh (`assets/dict/en.txt`) lấy từ gói [word-list](https://github.com/sindresorhus/word-list) (MIT, xem `assets/dict/LICENSE-word-list.txt`), lưu dạng nén tiền tố.

Mã nguồn: MIT. Font nhúng Inter và JetBrains Mono theo SIL Open Font License 1.1 (xem `assets/fonts/`).
