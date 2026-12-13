### Mới trong bản này
- **Smart Checkout** (như Android Studio): khi checkout bị git từ chối vì thay đổi local sẽ bị ghi đè, GitOne liệt kê các file đó và cho chọn:
  - *Smart Checkout*: tự stash, checkout rồi unstash (giữ nguyên file đã stage). Nếu thay đổi xung đột với nhánh mới thì mở màn Conflicts và giữ lại stash.
  - *Force Checkout*: checkout và bỏ các thay đổi đó.
  - *Don't Checkout*: ở lại nhánh hiện tại.
- **Thanh tiến trình cho mọi thao tác**: một đường mảnh chạy dưới thanh công cụ và thanh tiến trình ở thanh trạng thái. Thanh chạy qua lại khi git không báo phần trăm, hiện thời gian đã chạy khi thao tác lâu hơn 2 giây, và hiện tên từng bước của các thao tác nhiều bước (ví dụ Smart Checkout).
- **Màu cho nhánh và tag**, kèm icon, dùng thống nhất ở Log, sidebar, popup nhánh và trang Branches: nhánh hiện tại (HEAD) xanh lá, nhánh local xanh dương, nhánh remote tím, tag vàng.

### Tải về
- **Linux x86_64**: `gitone-<version>-linux-x86_64.tar.gz`: giải nén rồi chạy `./gitone [đường/dẫn/repo]` (cần driver Vulkan)
- **Windows x86_64**: `gitone-<version>-windows-x86_64.zip`: giải nén rồi chạy `gitone.exe`

Yêu cầu có `git` trong `PATH`.
