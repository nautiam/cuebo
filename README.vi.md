<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/cuebo-mark_nen-toi.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/brand/cuebo-mark_nen-sang.svg">
  <img alt="Cuebo" src="assets/brand/cuebo-mark_nen-sang.svg" width="64">
</picture>

# Cuebo

Ứng dụng mã nguồn mở trên máy tính để đặt cue trên một bản nhạc và phát timecode (LTC,
MIDI Timecode, Art-Net) khớp với bản nhạc đó, để hệ thống ánh sáng, video và pháo hoa tự
chạy theo. Chạy trên Windows, macOS và Linux. Giao diện có tiếng Anh và tiếng Việt.

English: [README.md](README.md).

## Tình trạng

Còn sớm, chưa dùng cho show được. Ứng dụng chưa có bản phát hành; bản thử lấy từ CI.

| Phần | Tình trạng |
|---|---|
| Dự án: tạo mới, mở, lưu, danh sách gần đây, hỏi trước khi mất thay đổi | Dùng được |
| Track: thêm, đổi tên, sắp xếp, màu, frame rate, offset, pre-roll, chỉ lại file nhạc đã chuyển chỗ | Dùng được |
| Dạng sóng, thước timecode, zoom (tới từng mẫu âm thanh), dải tổng quan, kim phát, đồng hồ timecode | Dùng được |
| Phím tắt (gán lại được phím của nhóm phát và cue), undo và redo, cài đặt, tiếng Anh và tiếng Việt | Dùng được |
| Âm thanh: nhạc trên một thiết bị, mỗi kênh gán cho nhạc hoặc LTC, LTC trên tối đa hai thiết bị nữa, và đồng hồ mức cho mọi kênh ra | Đã có trong mã; chưa thử trên máy Windows và Mac thật |
| Track dài tới 4 giờ: track dài hơn 90 phút được đọc một lần vào cache trên đĩa rồi phát từ đó, có giới hạn cache và **Xoá cache** | Đã có trong mã; chưa thử trên máy thật |
| Phát timecode (LTC, MIDI Timecode, Art-Net) | Đã có trong mã; chưa thử trên máy Windows và Mac thật |
| Loại cue và cue: thả, kéo, đặt nhãn, đánh số, fade, solo, khóa, ẩn, cắt và dán, Tới cue, Timeline Breakdown | Dùng được |
| Gõ TIME của cue trong bảng cue, chọn cue bằng khung kéo, ẩn hiện loại cue theo từng track, **Sửa mọi track…** | Dùng được |
| Vòng lặp A–B để tập một đoạn của track | Đã có trong mã; chưa thử bước nhảy timecode ở mỗi vòng trên máy thu thật |
| Template loại cue, nhập và xuất CSV và TAB, tự sao lưu | Dùng được |
| Cue nối tiếp: một cue chạy sau một cue khác một khoảng đặt trước, hoặc sau fade của nó, dù cue đó nằm ở đâu (cột TRIGGER và TRIGDELAY; file dự án phiên bản 3) | Dùng được |
| Xuất file âm thanh có LTC (chỉ LTC, LTC bên trái, LTC bên phải; WAV 24 bit) | Đã có trong mã; chưa đo trên máy Windows và Mac thật |
| Xuất marker cho Reaper (CSV) | Đã có trong mã; chưa thử trên chính REAPER |
| Xuất cue cho ChamSys MagicQ (CSV, nhập bằng Import TC Timings) | Đã có trong mã; bố cục file đã đo trên MagicQ 1.9.8.3, nhưng chưa thử với timecode từ nguồn đang chạy |
| Việc track làm khi hết (dừng, phát track kế, chuyển sang track kế rồi chờ), đọc trước track kế, Show Mode | Đã có trong mã; chưa thử trên máy Windows và Mac thật |
| Đọc LTC ghi sẵn trong file âm thanh: lấy frame rate và offset từ đó, và bỏ kênh LTC ra khỏi nhạc | Đã có trong mã; chưa thử với file thật của một show |
| Nhận timecode (LTC từ đầu vào âm thanh, MIDI Timecode, Art-Net) rồi theo dõi, hoặc chạy theo với nhạc | Đã có trong mã; chưa thử với thiết bị thật |
| Gửi thông điệp OSC từ mỗi cue (cột OSC, OSC mặc định cho từng loại cue, tối đa năm đích), nhận lệnh phát, vòng lặp A–B, âm lượng, Notes Overlay và lưu qua OSC, trả lời ping và phiên bản, và gửi trạng thái đi | Đã có trong mã; chưa thử với QLab hay bàn điều khiển |
| Hai khe phụ của mỗi track, **Media 2** và **Media 3**, nhận file video hoặc file âm thanh và phát tiếng của nó cùng nhạc; cửa sổ video cho màn hình khác, Notes Overlay; Media Line-Up để kéo cho video và tiếng khớp nhạc, và chỉnh âm lượng của từng khe | Đã có trong mã; chưa thử trên máy thật |
| Thanh menu macOS: các menu File, Track, Tools và Window, với phím đặt trong Cài đặt | Đã có trong mã; chưa thử trên máy Mac |
| Giao diện: bảng màu tối với màu nhấn đỏ cam, font đi kèm app, icon app, **Công cụ > Giới thiệu Cuebo** | Dùng được; icon chưa kiểm trong bộ cài thật |
| File log, `cuebo.log`, với **Công cụ > Mở thư mục log**, để gửi kèm khi báo lỗi | Đã có trong mã; chưa thử trên máy Windows và Mac thật |
| Phát nhạc ra khe thiết bị 2 và 3 | Đang làm |
| Tự mở lại thiết bị âm thanh bị mất khi được cắm lại: với khe 1, phát dừng và thiết bị được mở lại ở chỗ đã dừng, không tự phát tiếp; các khe LTC và đầu vào LTC cũng tự mở lại | Đã có trong mã; chưa thử trên máy Windows và Mac thật |
| Kim phát, timecode và cue chạy tiếp khi mất thiết bị của khe 1, và nhạc vào lại đúng chỗ | Đang làm |

Việc sắp làm nằm ở [lộ trình](docs/roadmap.md) (tiếng Anh).

## Dùng thử

1. **Tải bản dựng.** Mở thẻ *Actions* của kho mã, chọn lượt *CI* xanh mới nhất trên
   `main`, rồi tải artifact hợp với máy:

   | Artifact | Dành cho | Bên trong |
   |---|---|---|
   | `cuebo-app-windows-x64` | Windows, 64-bit | bộ cài `.exe` và `.msi` |
   | `cuebo-app-macos-arm64` | macOS, chip Apple | file `.dmg` |
   | `cuebo-app-macos-x64` | macOS, chip Intel | file `.dmg` |
   | `cuebo-app-linux-x64` | Linux, 64-bit | `.deb`, `.rpm` và AppImage |

   GitHub yêu cầu đăng nhập mới cho tải artifact. Tải xong thì giải nén.

   Các bản dựng nhắm tới Windows 10 và macOS 11 trở lên. Chúng chưa được chạy thử trên
   máy Windows hay Mac thật.

2. **Vượt qua cảnh báo phần mềm chưa ký.** Các bản dựng này chưa được ký.

   - Windows: SmartScreen báo đã bảo vệ máy. Chọn *More info*, rồi *Run anyway*.
   - macOS: mở file `.dmg` và kéo Cuebo vào Applications. Gatekeeper không cho mở app chưa
     ký bằng cách nhấp đúp.
     - Trước macOS 15: nhấn Control và bấm vào Cuebo (hoặc bấm chuột phải), chọn *Open*, rồi
       chọn *Open* lần nữa trong câu hỏi.
     - macOS 15 trở lên: cách đó không còn đủ. Mở Cuebo một lần (sẽ bị từ chối), rồi vào
       *System Settings > Privacy & Security*, tìm thông báo về Cuebo và bấm **Open Anyway**.
     - Với mọi phiên bản, có thể thay bằng gỡ cờ cách ly một lần trong Terminal:

     ```
     xattr -d com.apple.quarantine /Applications/Cuebo.app
     ```

   - Linux: cài file `.deb` (`sudo apt install ./<file>.deb`) hoặc `.rpm`, hoặc `chmod +x`
     file AppImage rồi chạy.

3. **Tạo một dự án.** Chọn *Dự án mới*, thả vài file nhạc vào cửa sổ (wav, mp3, flac,
   m4a, aac, ogg), rồi lưu. Phần còn lại có trong
   [hướng dẫn sử dụng](docs/vi/huong-dan-su-dung.md).

## Tài liệu

| Bạn cần | Đọc |
|---|---|
| Dùng ứng dụng | [Hướng dẫn sử dụng](docs/vi/huong-dan-su-dung.md) |
| Cue nối tiếp và các phần xuất | [Cue nối tiếp](docs/vi/huong-dan-su-dung.md#cue-nối-tiếp), [Xuất cue](docs/vi/huong-dan-su-dung.md#xuất-cue), [Reaper](docs/vi/huong-dan-su-dung.md#xuất-marker-cho-reaper), [ChamSys MagicQ](docs/vi/huong-dan-su-dung.md#xuất-cue-cho-chamsys-magicq), [File âm thanh có LTC](docs/vi/huong-dan-su-dung.md#xuất-file-âm-thanh-có-ltc) |
| Đang quen CuePoints | [Các điểm khác biệt](docs/known-differences.md) (tiếng Anh) |
| Thử phần cứng âm thanh | [Công cụ thử phần cứng](docs/tc-probe.md), [Danh sách kiểm trên máy thật](docs/hardware-checklist.md) (tiếng Anh) |
| Dựng và sửa mã nguồn | [Development](docs/development.md), [Architecture](docs/architecture.md) (tiếng Anh) |
| File `.cuebo` | [Project file format](docs/project-file-format.md) (tiếng Anh) |
| Những gì đã thay đổi | [Changelog](CHANGELOG.md) (tiếng Anh) |
| Gửi thay đổi | [Contributing](CONTRIBUTING.md) (tiếng Anh) |

Danh sách đầy đủ ở [docs/README.md](docs/README.md).

## Dựng từ mã nguồn

Cần Rust (bản stable), Node 22 và pnpm 10.

```
pnpm --dir app install
pnpm --dir app dev          # giao diện chạy trong trình duyệt, không đụng tới ổ đĩa
pnpm --dir app tauri dev    # ứng dụng trên máy tính
```

Trên Linux, ứng dụng cần các gói phát triển của WebKitGTK trước; danh sách gói, các lệnh
kiểm tra trước khi commit và cách bố trí mã nguồn có trong
[docs/development.md](docs/development.md).

## Giấy phép

- Cuebo, bản quyền 2026 của Hoang Anh Tuan, theo giấy phép GPL-3.0-or-later. Xem [LICENSE](LICENSE).
- Font Be Vietnam Pro và JetBrains Mono theo SIL Open Font License 1.1; giấy phép của chúng
  nằm trong `app/src/assets/fonts/`.

Toàn văn thông báo nằm trong [NOTICE](NOTICE) (tiếng Anh).

Cuebo theo bố cục và phím tắt mặc định của CuePoints để người đã quen dùng được ngay.
Đây là một chương trình riêng, viết lại từ đầu, không liên quan tới CuePoints và không
đọc hay ghi file của CuePoints.
