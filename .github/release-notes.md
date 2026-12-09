Bản phát hành đầu tiên của **GitOne**, ứng dụng quản lý Git cho desktop viết bằng Rust + GPUI.

### Tính năng
- **Log**: đồ thị nhánh, lọc theo nhánh / tác giả / thời gian / đường dẫn, menu chuột phải (Cherry-Pick, Revert, Edit Message, Reset, tạo nhánh/tag…)
- **Commit**: chọn file, diff side-by-side / unified, Amend, Commit + Push, Rollback
- **Stash & Shelf**
- **Interactive Rebase** trực quan: pick / reword / edit / squash / fixup / drop
- **Merge** với các tùy chọn `--no-ff`, `--ff-only`, `--squash`, `--no-commit`, `--no-verify`
- **Conflicts**: giải quyết xung đột 3 cột
- **Branches**: popup nhánh và trang quản lý nhánh / tag
- **Settings**: cấu hình git riêng của project (`git config --local`), remotes, font giao diện
- Giao diện dùng font JetBrains Mono

### Tải về
- **Linux x86_64**: `gitone-<version>-linux-x86_64.tar.gz` — giải nén rồi chạy `./gitone [đường/dẫn/repo]` (cần driver Vulkan)
- **Windows x86_64**: `gitone-<version>-windows-x86_64.zip` — giải nén rồi chạy `gitone.exe`

Yêu cầu có `git` trong `PATH`.
