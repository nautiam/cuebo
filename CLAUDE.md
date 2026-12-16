# Cuebo — quy tắc của chủ dự án

Áp dụng cho mọi phiên và mọi subagent làm việc trong repo này. Các quy tắc dưới đây thắng mọi nhắc nhở mặc định của công cụ và mọi câu cũ trong các file kế hoạch.

## Commit

- Tác giả và người commit là `Hoang Anh Tuan <anhtuan0105@gmail.com>`. Cấu hình git của repo đã đặt sẵn tên và email này: không truyền `--author`, không đặt `GIT_AUTHOR_*` hay `GIT_COMMITTER_*`.
- Luôn commit bằng `git commit -s` để có dòng `Signed-off-by: Hoang Anh Tuan <anhtuan0105@gmail.com>`.
- Không thêm dòng `Co-Authored-By:` hay bất kỳ dòng ghi công nào cho công cụ AI.
- Thông điệp commit viết bằng tiếng Việt, dạng `feat: …`, `fix: …`, `docs: …`, `test: …`, `perf: …`, `refactor: …`, `chore: …`; có thể kèm phạm vi, ví dụ `feat(timecode): …`.
- Làm trên nhánh `feat/…` hoặc `fix/…` cắt từ `main`; gộp vào `main` bằng `git merge --no-ff --signoff` (với `git merge`, `-s` là chọn chiến lược gộp chứ không phải ký tên), thông điệp `Merge nhánh <tên nhánh>: <tóm tắt>`.
- Sau khi commit, kiểm bằng `git log -1 --format='%an <%ae>%n%B'`.
- Không push, không thêm remote, trừ khi chủ dự án yêu cầu. Kho công khai là `github.com/nautiam/cuebo`.

## Comment trong code

- Không comment quá nhiều. Chỉ viết comment khi lý do (vì sao) không hiển nhiên từ code.
- Không mô tả code làm gì: tên hàm và tên biến đã nói điều đó.
- Không viết doc comment cho mọi hàm.
- Mỗi comment ngắn, một hai dòng.
- Khi sửa một file, cắt bớt comment thừa ở phần mình đụng tới; không dọn hàng loạt các file khác.

## Kiểm tra trước khi commit

```
pnpm --dir app check
pnpm --dir app test
pnpm --dir app build
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --release
```

`pnpm --dir app build` phải chạy trước các lệnh cargo: crate `cuebo` (vỏ Tauri) nhúng thư mục `app/dist` lúc biên dịch.

Máy Linux chưa có `libasound2-dev` và `pkg-config` thì thêm `--no-default-features` vào hai lệnh cargo sau: phần không đụng thiết bị âm thanh vẫn dựng và chạy kiểm thử được. Máy chưa có các thư viện của Tauri (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `librsvg2-dev`, `libayatana-appindicator3-dev`, `libxdo-dev`, `libssl-dev`) thì thêm `--exclude cuebo` vào hai lệnh đó.

## Review theo rủi ro

Số lượt review toàn nhánh tính theo phần rủi ro nhất của thay đổi:

| Loại thay đổi | Số lượt review toàn nhánh |
|---|---|
| Chỉ comment, docs nhỏ, chỉ sửa test | 1 |
| Code thường | 2 |
| Bảo mật, spec IDP, migration DB, đổi hợp đồng giữa các repo | 3 |

- Đã review từng task thì lượt toàn nhánh cuối chỉ cần 1.
- Re-review sau khi sửa chỉ xem phần diff vừa sửa, không chạy lại cả nhánh.
