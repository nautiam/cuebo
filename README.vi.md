<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/cuebo-logo_ngang_nen-toi.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/brand/cuebo-logo_ngang_nen-sang.svg">
  <img alt="Cuebo" src="assets/brand/cuebo-logo_ngang_nen-sang.svg" width="320">
</picture>

# Cuebo

Ứng dụng mã nguồn mở trên máy tính để đặt cue trên một bản nhạc và phát timecode (LTC,
MIDI Timecode, Art-Net) khớp với bản nhạc đó, để hệ thống ánh sáng, video và pháo hoa tự
chạy theo. Chạy trên Windows, macOS và Linux. Giao diện có tiếng Anh và tiếng Việt.

English: [README.md](README.md).

## Tình trạng

Còn sớm, chưa dùng cho show được. Bản phát hành mới nhất, 0.4.0, là bản pre-release trên trang
[Releases](https://github.com/nautiam/cuebo/releases); bản thử của `main` lấy từ CI.

| Phần | Tình trạng |
|---|---|
| Dự án: tạo mới, mở, lưu, danh sách gần đây, hỏi trước khi mất thay đổi | Dùng được |
| Track: thêm, đổi tên, sắp xếp, màu, frame rate, offset, pre-roll, chỉ lại file nhạc đã chuyển chỗ | Dùng được |
| Dạng sóng, thước timecode, zoom (tới từng mẫu âm thanh), dải tổng quan, kim phát, đồng hồ timecode | Dùng được |
| Phím tắt (gán lại được phím của nhóm phát và cue), undo và redo, cài đặt, tiếng Anh và tiếng Việt | Dùng được |
| Âm thanh: nhạc trên tối đa ba thiết bị (khe 1, và khe 2 và 3 khi bật **Phát nhạc**), mỗi kênh gán cho nhạc hoặc LTC, và đồng hồ mức cho mọi kênh ra | Đã có trong mã; chưa thử trên máy Windows, Mac hay Linux thật |
| Track dài tới 4 giờ: track dài hơn 90 phút được đọc một lần vào cache trên đĩa rồi phát từ đó, có giới hạn cache và **Xóa cache** | Đã có trong mã; chưa thử trên máy thật |
| Phát timecode (LTC, MIDI Timecode, Art-Net) | Đã có trong mã; đã đọc lại được trên một máy Windows 11, chưa thử với máy thu thật, cũng chưa thử trên máy Mac hay Linux thật |
| Loại cue và cue: thả, kéo, đặt nhãn, đánh số, fade, solo, khóa, ẩn, cắt và dán, Tới cue, Timeline Breakdown | Dùng được |
| Gõ TIME của cue trong bảng cue, chọn cue bằng khung kéo, ẩn hiện loại cue theo từng track, **Sửa mọi track…** | Dùng được |
| Vòng lặp A–B để tập một đoạn của track | Đã có trong mã; chưa thử bước nhảy timecode ở mỗi vòng trên máy thu thật |
| Template loại cue, nhập và xuất CSV và TAB, tự sao lưu | Dùng được |
| Cue nối tiếp: một cue chạy sau một cue khác một khoảng đặt trước, hoặc sau fade của nó, dù cue đó nằm ở đâu (cột TRIGGER và TRIGDELAY; file dự án phiên bản 3) | Dùng được |
| Xuất file âm thanh có LTC (chỉ LTC, LTC bên trái, LTC bên phải; WAV 24 bit) | Đã có trong mã; Cuebo đã đọc lại được các file này trên Windows, chưa thử với máy đọc LTC khác |
| Xuất marker cho Reaper (CSV) | Đã có trong mã; chưa thử trên chính REAPER |
| Xuất cue cho ChamSys MagicQ (CSV, nhập bằng Import TC Timings) | Đã có trong mã; bố cục file đã đo trên MagicQ 1.9.8.3, nhưng chưa thử với timecode từ nguồn đang chạy |
| Xuất timecode cho grandMA3 (XML, mỗi cue một Goto; cue phải ghi sẵn trên bàn), và nhập timecode do bàn xuất ra | Đã có trong mã; bố cục file đã thử trên grandMA3 onPC 2.5.1.1, và việc nhập đã thử với file do nó xuất ra |
| Xuất sequence và timecode cho grandMA2 (XML), và nhập timecode do bàn xuất ra | Đã có trong mã; đã thử trên grandMA2 onPC 3.9.63.11 bằng đồng hồ của chính nó và với file do nó xuất ra, nhưng chưa thử với timecode từ nguồn ngoài |
| Gửi cue sang ETC Eos qua mạng, thành event list (cue phải ghi trên bàn) | Đã có trong mã; đã thử trên ETCnomad 3.3.11.29 trên Windows, chưa thử trên bàn Eos |
| Xuất bảng cue để in (HTML) | Đã có trong mã |
| Việc track làm khi hết (dừng, phát track kế, chuyển sang track kế rồi chờ), đọc trước track kế, Show Mode | Đã có trong mã; đã thử bằng script trên một máy Windows 11, chưa thử trên máy Mac hay Linux thật |
| Đọc LTC ghi sẵn trong file âm thanh: lấy frame rate và offset từ đó, và bỏ kênh LTC ra khỏi nhạc | Đã có trong mã; chưa thử với file thật của một show |
| Nhận timecode (LTC từ đầu vào âm thanh, MIDI Timecode, Art-Net) rồi theo dõi, hoặc chạy theo với nhạc | Đã có trong mã; chưa thử với thiết bị thật |
| Gửi thông điệp OSC từ mỗi cue (cột OSC, OSC mặc định cho từng loại cue, tối đa năm đích), nhận lệnh phát, vòng lặp A–B, âm lượng, Notes Overlay và lưu qua OSC, trả lời ping và phiên bản, và gửi trạng thái đi | Đã có trong mã; chưa thử với QLab hay bàn điều khiển |
| Hai khe phụ của mỗi track, **Media 2** và **Media 3**, nhận file video hoặc file âm thanh và phát tiếng của nó cùng nhạc; cửa sổ video cho màn hình khác, Notes Overlay; Media Line-Up để kéo cho video và tiếng khớp nhạc, và chỉnh âm lượng của từng khe | Đã có trong mã; chưa thử trên máy thật |
| Thanh menu macOS: các menu File, Track, Tools và Window, với phím đặt trong Cài đặt | Đã có trong mã; chưa thử trên máy Mac |
| Giao diện: bảng màu tối với màu nhấn đỏ cam, font đi kèm app, icon app, **Công cụ > Giới thiệu Cuebo** | Dùng được; icon chưa kiểm trong bộ cài thật |
| Bảng cue, các menu và Cài đặt dùng được chỉ bằng bàn phím, và trình đọc màn hình đọc tên track | Đã có trong mã; chưa thử với trình đọc màn hình trên từng hệ điều hành |
| File log, `cuebo.log`, với **Công cụ > Mở thư mục log**, để gửi kèm khi báo lỗi | Đã có trong mã; chưa thử trên máy Windows, Mac hay Linux thật |
| Tự mở lại thiết bị âm thanh bị mất khi được cắm lại, ở khe 1, các khe LTC và đầu vào LTC | Đã có trong mã; chưa thử trên máy Windows, Mac hay Linux thật |
| Kim phát, timecode và cue chạy tiếp khi mất thiết bị của khe 1, và nhạc vào lại đúng chỗ | Đã có trong mã; chưa thử trên máy thật |

Việc sắp làm nằm ở [lộ trình](docs/roadmap.md) (tiếng Anh).

## Dùng thử

### Tải và kiểm file

Mở trang [Releases](https://github.com/nautiam/cuebo/releases), rồi ở bản phát hành mới
nhất, tải file hợp với máy (`<version>` là số phiên bản, ví dụ `0.4.0`):

| Dành cho | File |
|---|---|
| Windows, 64-bit | `Cuebo_<version>_x64-setup.exe` hoặc `Cuebo_<version>_x64_en-US.msi` |
| macOS, chip Apple | `Cuebo_<version>_aarch64.dmg` |
| macOS, chip Intel | `Cuebo_<version>_x64.dmg` |
| Linux, 64-bit | `Cuebo_<version>_amd64.deb` hoặc `Cuebo-<version>-1.x86_64.rpm` |

Chưa có AppImage.

Kiểm file vừa tải với `SHA256SUMS.txt` của cùng bản phát hành. Số in ra phải trùng với dòng
của file đó:

- Windows, trong PowerShell: `Get-FileHash -Algorithm SHA256 <file>`
- macOS: `shasum -a 256 <file>`
- Linux, trong thư mục có cả file tải về và `SHA256SUMS.txt`:
  `sha256sum -c --ignore-missing SHA256SUMS.txt`

Cuebo cần máy 64-bit chạy một trong các hệ sau:

- Windows 10 hoặc 11, x64.
- macOS 11 trở lên, chip Apple hoặc Intel.
- Linux x64 mới bằng Ubuntu 22.04 hay Debian 12 trở lên (bản Linux được dựng trên Ubuntu
  22.04), hoặc Fedora, có WebKitGTK 4.1.

Track dài hơn 90 phút được đọc vào cache trên đĩa, lúc đầu tới 20 GB; giới hạn đặt trong
**Cài đặt > Đầu ra âm thanh**. Cuebo mới được thử bằng script trên
một máy Windows 11, không có thiết bị show, và chưa thử trên máy Mac hay Linux thật.

Các bản dựng này chưa có chứng chỉ ký mã: bản Windows không được ký, bản macOS chỉ được ký ad
hoc, không có Apple Developer ID và không được notarize. Vì vậy Windows và macOS cảnh báo ở
lần mở đầu; mục của từng hệ điều hành dưới đây nói cách vượt qua.

### Windows

- **`.exe` hay `.msi`.** File `.exe` cài Cuebo cho riêng bạn, không cần quyền quản trị. File
  `.msi` cài cho mọi tài khoản trên máy và hỏi quyền quản trị; hợp với máy do bộ phận IT
  quản lý.
- **WebView2.** Cuebo vẽ cửa sổ bằng Microsoft Edge WebView2, có sẵn trên Windows 11 và
  Windows 10 đã cập nhật. Máy nào chưa có thì bộ cài tải về, nên máy đó cần mạng một lần.
  Với máy không bao giờ nối mạng, tải *Evergreen Standalone Installer* của WebView2 từ trang
  của Microsoft trên một máy khác, rồi chạy nó trên máy không mạng trước bộ cài của Cuebo.
- **Cảnh báo SmartScreen.** SmartScreen báo đã bảo vệ máy. Chọn *More info*, rồi *Run anyway*.
- **Lần mở đầu.** Khi Cuebo nhận Art-Net hay lệnh OSC từ mạng, tường lửa của Windows hỏi có
  cho phép không; xem [Hệ điều hành hỏi gì ở lần đầu](docs/vi/huong-dan-su-dung.md#hệ-điều-hành-hỏi-gì-ở-lần-đầu).
- **Cập nhật.** Cuebo không tự cập nhật. Tải bản phát hành mới rồi chạy cùng loại bộ cài
  như lần trước, `.exe` hay `.msi`; bộ cài thay bản cũ. Cài đặt, bản sao lưu và dự án vẫn còn.
  Chưa thử trên máy thật.
- **Gỡ cài đặt.** Trên Windows 11: *Settings > Apps > Installed apps*, chọn Cuebo, rồi
  *Uninstall*; trên Windows 10: *Settings > Apps > Apps & features*. Cách này dùng được cho cả
  bản `.exe` lẫn `.msi`.
- **Khi có trục trặc.** Nếu Cuebo không mở, hoặc cửa sổ trắng trơn, hãy kiểm WebView2: chạy
  bộ cài WebView2 của Microsoft, rồi mở lại Cuebo.

### macOS

- **Chọn file theo chip.** Xem chip của máy trong *Apple menu > About This Mac*: *Apple M…*
  là chip Apple (`aarch64`), *Intel* là chip Intel (`x64`).
- **Cài.** Mở file `.dmg` và kéo Cuebo vào Applications.
- **Vượt qua Gatekeeper.** Gatekeeper không cho mở app chưa ký bằng cách bấm đúp.
  - macOS 15 trở lên: mở Cuebo một lần (sẽ bị từ chối), rồi vào *System Settings > Privacy &
    Security*, tìm thông báo về Cuebo, bấm **Open Anyway**, rồi xác nhận.
  - macOS 11 tới 14: nhấn Control và bấm vào Cuebo (hoặc bấm chuột phải), chọn *Open*, rồi
    chọn *Open* lần nữa trong câu hỏi.
  - Với mọi phiên bản, có thể thay bằng gỡ cờ cách ly một lần trong Terminal:

    ```
    xattr -d com.apple.quarantine /Applications/Cuebo.app
    ```

- **Lần mở đầu.** macOS hỏi quyền micro, thư mục Documents hay mạng cục bộ khi Cuebo cần
  tới; xem [Hệ điều hành hỏi gì ở lần đầu](docs/vi/huong-dan-su-dung.md#hệ-điều-hành-hỏi-gì-ở-lần-đầu).
- **Cập nhật.** Cuebo không tự cập nhật. Mở file `.dmg` mới, kéo Cuebo vào Applications và
  thay bản cũ, rồi vượt cảnh báo lần nữa. Mỗi bản dựng có chữ ký ad hoc riêng, nên macOS có
  thể hỏi lại quyền micro, Documents, mạng cục bộ và tường lửa. Cài đặt, bản sao lưu và dự án
  vẫn còn. Chưa thử trên máy Mac thật.
- **Gỡ cài đặt.** Kéo Cuebo từ Applications vào Thùng rác.
- **Khi có trục trặc.** Nếu macOS báo Cuebo bị hỏng hay không mở được, hoặc không có nút
  **Open Anyway**, chạy lệnh `xattr` ở trên.

### Linux

- **Cài.** Gói `.deb` cho Ubuntu và Debian, gói `.rpm` cho Fedora và các bản cùng họ:

  ```
  sudo apt install ./Cuebo_<version>_amd64.deb
  sudo dnf install ./Cuebo-<version>-1.x86_64.rpm
  ```

  Gói có tên `cuebo`; Cuebo có trong menu ứng dụng, hoặc chạy lệnh `cuebo`.
- **Cuebo cần gì.** Gói `.deb` phụ thuộc WebKitGTK 4.1 và GTK 3 cho cửa sổ
  (`libwebkit2gtk-4.1-0`, `libgtk-3-0`) và ALSA cho âm thanh (`libasound2`), nên `apt` cài
  kèm chúng với Cuebo. Gói `.rpm` đòi ALSA (`alsa-lib`); nó có đòi thêm WebKitGTK và GTK hay
  không thì chưa kiểm, nên nếu Cuebo không mở được, cài `webkit2gtk4.1` và `gtk3` bằng `dnf`.
  Cuebo phát qua ALSA; trên máy có PipeWire hay PulseAudio, thiết bị ALSA của
  chúng cũng có trong danh sách.
- **Video.** Phát video cần các plugin GStreamer không cài kèm Cuebo; trên Ubuntu 24.04:
  `sudo apt install gstreamer1.0-plugins-bad gstreamer1.0-libav`. Xem
  [Video](docs/vi/huong-dan-su-dung.md#video).
- **X11 và Wayland.** Cuebo chạy được trong cả hai loại phiên. Trên Wayland, hệ thống quyết
  định cửa sổ mở ở đâu, nên cửa sổ video có thể không về đúng chỗ cũ; mở Cuebo bằng
  `GDK_BACKEND=x11 cuebo` thì nó chạy qua XWayland (chưa thử với Cuebo).
- **Cập nhật.** Cuebo không tự cập nhật. Cài gói mới bằng đúng lệnh `apt` hay `dnf` ở trên;
  gói mới thay bản cũ. Cài đặt, bản sao lưu và dự án vẫn còn. Chưa thử trên máy thật.
- **Gỡ cài đặt.** Tên gói là `cuebo`: `sudo apt remove cuebo` hoặc `sudo dnf remove cuebo`.
- **Khi có trục trặc.** `dpkg -i` không cài các gói Cuebo cần; dùng `apt install ./…` như ở
  trên, hoặc chạy `sudo apt -f install` sau đó. Nếu cửa sổ trắng trơn với một số driver đồ
  họa, một lỗi đã biết của WebKitGTK, thử `WEBKIT_DISABLE_DMABUF_RENDERER=1 cuebo` (chưa thử
  với Cuebo).

### Nơi Cuebo giữ file

Dự án nằm ở nơi bạn lưu, dưới dạng file `.cuebo`; template nằm trong
`Documents/Cuebo/Templates/`. Cài đặt (`settings.json`), bản sao lưu, cache của track dài và
log nằm trong các thư mục riêng của Cuebo, khác nhau theo hệ điều hành: bảng ở
[Cuebo lưu gì ở đâu](docs/vi/huong-dan-su-dung.md#cuebo-lưu-gì-ở-đâu). Gỡ Cuebo không xóa dự
án của bạn. Muốn xóa luôn cài đặt, bản sao lưu, cache và log thì xóa các thư mục đó. Trên Windows, xóa cả
`%LOCALAPPDATA%\io.github.nautiam.cuebo\`: thư mục này chứa log và các file WebView2 giữ cho
Cuebo.

### Tạo một dự án

Chọn *Dự án mới*, thả vài file nhạc vào cửa sổ (wav, mp3, flac, m4a, aac, ogg), rồi lưu.
Phần còn lại có trong [hướng dẫn sử dụng](docs/vi/huong-dan-su-dung.md).

### Báo lỗi

Mở một issue ở trang [Issues](https://github.com/nautiam/cuebo/issues). Ghi rõ hệ điều hành
và phiên bản, file đã cài, bạn đã làm gì và chuyện gì xảy ra. Đính kèm log: **Công cụ > Mở
thư mục log** mở chỗ chứa nó; đọc
[Gửi log khi báo lỗi](docs/vi/huong-dan-su-dung.md#gửi-log-khi-báo-lỗi) trước, vì log có thể
ghi tên file và thư mục của bạn. Các trục trặc khác và ý nghĩa của chúng có trong
[Khi có trục trặc](docs/vi/huong-dan-su-dung.md#khi-có-trục-trặc).

### Thử một bản phát hành trên thiết bị thật

[Danh sách kiểm phần cứng](docs/hardware-checklist.md) (tiếng Anh) liệt kê những gì kiểm
thử tự động không kiểm được: thiết bị âm thanh, cổng MIDI và mạng thật, trên từng hệ điều
hành. Chép nó ra, điền dần khi thử, rồi đính kèm vào một issue.

### Bản dựng thử của main

Bản dựng thử của `main` nằm ở thẻ *Actions* của kho mã: chọn lượt *CI* xanh mới nhất rồi tải
artifact `cuebo-app-…` hợp với máy. GitHub yêu cầu đăng nhập trước, và artifact là file zip.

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
- Giấy phép của các thư viện dựng sẵn trong Cuebo nằm trong
  [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) (tiếng Anh).

Toàn văn thông báo nằm trong [NOTICE](NOTICE) (tiếng Anh).

Cuebo theo bố cục và phím tắt mặc định của CuePoints để người đã quen dùng được ngay.
Đây là một chương trình riêng, viết lại từ đầu, không liên quan tới CuePoints và không
đọc hay ghi file của CuePoints.
