# Hướng dẫn sử dụng Cuebo

English: [../user-guide.md](../user-guide.md).

Hướng dẫn này viết cho các bản dựng thử từ `main`. Cuebo còn sớm và chưa sẵn sàng cho show:
nó phát các track qua một thiết bị âm thanh, và qua thiết bị thứ hai hay thứ ba nếu bạn
muốn, đặt cue trên track, chuyển từ track này sang track kế, khóa dự án trong lúc chạy show,
và phát timecode ra LTC, MIDI Timecode và Art-Net, nhưng mới được thử bằng script trên một máy
Windows 11, chưa thử với thiết bị show hay trên máy Mac thật. Việc sắp làm nằm ở
[lộ trình](../roadmap.md) (tiếng Anh).

Tên nút và tên trường dưới đây viết đúng như trên giao diện tiếng Việt.

- [Cài đặt ứng dụng](#cài-đặt-ứng-dụng)
- [Màn hình khởi động](#màn-hình-khởi-động)
- [Cửa sổ chính](#cửa-sổ-chính)
- [Dự án](#dự-án)
- [Track](#track)
- [Frame rate, offset và pre-roll](#frame-rate-offset-và-pre-roll)
- [File có LTC ghi sẵn](#file-có-ltc-ghi-sẵn)
- [Dạng sóng](#dạng-sóng)
- [Phát và đồng hồ timecode](#phát-và-đồng-hồ-timecode)
- [Âm thanh và timecode ra](#âm-thanh-và-timecode-ra)
- [Chạy theo timecode từ máy khác](#chạy-theo-timecode-từ-máy-khác)
- [OSC: thông điệp từ cue và lệnh từ máy khác](#osc-thông-điệp-từ-cue-và-lệnh-từ-máy-khác)
- [Video](#video)
- [Chạy show](#chạy-show)
- [Loại cue](#loại-cue)
- [Sao lưu](#sao-lưu)
- [Undo và redo](#undo-và-redo)
- [Cài đặt](#cài-đặt)
- [Phím tắt](#phím-tắt)
- [Khi có trục trặc](#khi-có-trục-trặc)
- [Cuebo lưu gì ở đâu](#cuebo-lưu-gì-ở-đâu)

## Cài đặt ứng dụng

Tải bộ cài của máy mình từ trang [Releases](https://github.com/nautiam/cuebo/releases) và
kiểm nó với `SHA256SUMS.txt`, như ở [Tải và kiểm file](../../README.vi.md#tải-và-kiểm-file).
Máy cần gì, cách cài, cách vượt cảnh báo phần mềm chưa có chứng chỉ ký mã, cách cập nhật, gỡ
cài đặt và xử lý trục trặc của từng hệ điều hành có trong README:

- [Windows](../../README.vi.md#windows): bộ cài `.exe` hoặc `.msi`, SmartScreen.
- [macOS](../../README.vi.md#macos): file `.dmg` theo chip, Gatekeeper.
- [Linux](../../README.vi.md#linux): gói `.deb` hoặc `.rpm`, các gói thêm cho video.
- [Báo lỗi](../../README.vi.md#báo-lỗi).
- [Thử một bản phát hành trên thiết bị thật](../../README.vi.md#thử-một-bản-phát-hành-trên-thiết-bị-thật).

Bộ cài `.msi` cài Cuebo cho mọi người dùng trên máy nên cần quyền quản trị (admin). Muốn cài
im lặng thì chạy nó với quyền admin, ví dụ trong PowerShell:
`Start-Process msiexec -Verb RunAs -ArgumentList '/i Cuebo_0.4.0_x64_en-US.msi /qn'`. Chạy `/qn` mà không có
quyền admin thì bộ cài thất bại với mã 1603 (Error 1925), và Windows không hiện hộp UAC.

Gỡ Cuebo không xóa dự án và template của bạn; các chỗ Cuebo giữ file có trong
[Cuebo lưu gì ở đâu](#cuebo-lưu-gì-ở-đâu).

### Hệ điều hành hỏi gì ở lần đầu

Lần đầu Cuebo dùng một số phần của máy, hệ điều hành sẽ hỏi bạn. Hãy đồng ý với phần bạn dùng;
sau này đổi lại được.

| Khi nào | Ai hỏi | Nếu bạn từ chối |
|---|---|---|
| Bạn chọn **LTC từ đầu vào âm thanh** làm nguồn trong **Cài đặt > Timecode** | macOS hỏi quyền **micro**: Cuebo nghe đầu vào đó để lấy timecode, không ghi âm gì. | Không có timecode vào. Bật Cuebo trong *System Settings > Privacy & Security > Microphone*. Trên Windows, xem *Settings > Privacy & security > Microphone > Let desktop apps access your microphone*. |
| Cuebo liệt kê hay lưu [template](#template) | macOS hỏi quyền vào thư mục **Documents**, nơi giữ template. | Danh sách template trống. Bật *Documents Folder* cho Cuebo trong *System Settings > Privacy & Security > Files and Folders*. |
| Cuebo gửi hay nhận Art-Net hoặc OSC qua mạng | macOS 15 trở lên hỏi quyền **mạng cục bộ** (Local Network). | Không gì tới được mạng hay từ mạng vào. Bật Cuebo trong *System Settings > Privacy & Security > Local Network*. |
| Cuebo nhận **Art-Net timecode**, hoặc lệnh OSC với **Nghe trên** là một giao diện mạng ([Cài đặt > OSC](#cài-đặt--osc)) | **Tường lửa**: Windows luôn hỏi, macOS hỏi khi tường lửa đang bật. **Chỉ máy này** thì không cần hỏi. | Máy khác không gửi vào được. Trên Windows, cho phép Cuebo trong *Windows Security > Firewall & network protection > Allow an app through firewall*, ít nhất với mạng riêng (Private). Trên macOS, cho phép trong *System Settings > Network > Firewall > Options*. |

Khi Cuebo còn chưa được ký, macOS có thể hỏi lại về tường lửa sau mỗi lần cập nhật.

Trên Linux không có gì hỏi. Nếu tường lửa như `ufw` đang bật, hãy mở các cổng Cuebo nghe:
cổng UDP 6454 cho Art-Net timecode, và **Cổng nghe** UDP trong
[Cài đặt > OSC](#cài-đặt--osc) (lúc đầu là 8000) cho lệnh OSC.

## Màn hình khởi động

Cuebo mở ra màn hình khởi động với hai nút, một ô chọn và một danh sách:

- **Dự án mới** tạo một dự án trống, chưa lưu, tên là *Chưa đặt tên*. Ô **Loại cue** bên
  cạnh cho dự án bắt đầu với bảy loại cue mặc định hoặc với các loại của một
  [template](#template).
- **Mở…** hỏi một file `.cuebo`.
- **Dự án gần đây** liệt kê mười dự án bạn mở hoặc lưu gần nhất, mới nhất ở trên. Bấm
  vào một dự án để mở. Nếu file của nó không mở được nữa, thông báo về việc đó có nút
  **Bỏ khỏi danh sách**, nút này chỉ bỏ dự án khỏi danh sách, không xóa file.

Khi đã cài Cuebo, bấm đúp vào một file `.cuebo` cũng mở nó trong Cuebo. Nếu Cuebo đang
chạy, file mở trong cửa sổ đang mở, và Cuebo hỏi trước về thay đổi chưa lưu, như **Mở…**.
Khi đang ở Show Mode, Cuebo hỏi trước có mở dự án khác không; **Hủy** giữ nguyên show.
Cuebo mở mỗi lần một dự án: mở nhiều file cùng lúc thì chỉ file đầu tiên được mở.

## Cửa sổ chính

```
┌──────────────┬──────────────────────────────────────────┬───────────────┐
│ Track     ⋯  │ loại cue (hiện còn trống)                │ Timecode      │
│              ├──────────────────────────────────────────┤ 01:00:12:08   │
│ ▌Mở màn      │ thước timecode                           │ 30 FPS        │
│ ▌Phần một    │ dạng sóng                                │               │
│ ▌Kết         │                                          │               │
│              ├──────────────────────────────────────────┤               │
│              │ dải tổng quan cả track                   │               │
│              ├──────────────────────────────────────────┤               │
│ + Mới   Sửa  │ Thông tin track                          │               │
├──────────────┴──────────────────────────────────────────┴───────────────┤
│ ⚙   ⏮  ▶  ↺   0:12 ───●───────────────────  3:48   OUT ━━●━  LTC ━●━ ◁) │
└─────────────────────────────────────────────────────────────────────────┘
```

| Vùng | Để làm gì |
|---|---|
| **Track** (bên trái) | Các track của dự án, theo thứ tự show. Nút **⋯** ở trên cùng là menu dự án, nút cờ lê cạnh nó là menu Công cụ, và nút cửa sổ sau đó là menu Cửa sổ; **Track mới** và **Sửa** nằm ở dưới cùng. |
| **Loại cue** (trên dạng sóng) | Mỗi loại cue một phím. Bấm vào một loại để thả cue tại kim phát. Nút **⋯** mở menu loại cue. |
| **Dạng sóng** (ở giữa) | Track đang chọn, có thước timecode ở trên và dải tổng quan cả track ở dưới. |
| **Cue kế và thông tin track** (dưới dạng sóng) | Cue kế kèm đếm ngược, rồi file nhạc, thời lượng, định dạng, frame rate, offset, pre-roll và việc track làm khi hết (**Khi hết track**) của track đang chọn. Nếu thiếu file thì báo ở đây, kèm nút **Chỉ file…**. Mod+T đổi phần thông tin track thành Timeline Breakdown. |
| **Timecode và cue** (bên phải) | Timecode tại kim phát, frame rate của track, và bên dưới là bảng cue của track đang chọn. |
| **Điều khiển phát** (dưới cùng) | Cài đặt, về đầu, về cuối, phát hoặc tạm dừng, quay về điểm bắt đầu khi dừng, vòng lặp A–B, Show Mode, thanh vị trí, âm lượng nhạc (**OUT**), mức LTC, nút tắt LTC, nút tắt OSC (**Tắt OSC**) và đồng hồ mức của khe 1 (xem *Đồng hồ mức*). Ở đầu bên phải có dòng báo khi không có thiết bị âm thanh. |

Tiêu đề cửa sổ là tên dự án. Dấu chấm đứng trước (`• Chưa đặt tên — Cuebo`) nghĩa là có
thay đổi chưa lưu.

Menu Công cụ (nút cờ lê) có **Bật Notes Overlay** (xem [Notes Overlay](#notes-overlay)),
**Media Line-Up** (xem [Media Line-Up](#media-line-up)), **Mở thư mục log** (xem
[Gửi log khi báo lỗi](#gửi-log-khi-báo-lỗi)) và **Giới thiệu Cuebo**. **Giới
thiệu Cuebo** cho biết phiên bản, dòng *Copyright (C) 2026 Hoang Anh Tuan* như trong `NOTICE`,
giấy phép (*Phần mềm tự do theo Giấy phép Công cộng GNU, phiên bản 3 trở lên
(GPL-3.0-or-later).*) và *Không có bất kỳ bảo hành nào.* **Đóng** để tắt hộp. Trên macOS, thanh
menu còn có mục **About Cuebo** của hệ điều hành, trong menu Cuebo, ghi tên, phiên bản và cùng
dòng bản quyền đó.

## Dự án

Một dự án là một file có đuôi `.cuebo`. File này chứa các track và thông số của chúng.
Nó không chứa nhạc: nó chỉ tới các file nhạc ở nơi chúng đang nằm.

Menu dự án (nút **⋯** phía trên danh sách track) có:

| Lệnh | Phím tắt | Tác dụng |
|---|---|---|
| **Dự án mới** | | Tạo một dự án trống. |
| **Mở…** | Ctrl/Cmd+O | Mở một file `.cuebo`. |
| **Lưu** | Ctrl/Cmd+S | Lưu vào file của dự án. Lần đầu sẽ hỏi nơi lưu. |
| **Lưu thành…** | Ctrl/Cmd+Shift+S | Lưu ra file mới và làm việc tiếp trên file đó. |
| **Sửa mọi track…** | | Xem [Sửa track](#sửa-track). |
| **Nhập cue…** | Ctrl/Cmd+Shift+I | Xem [Nhập cue](#nhập-cue). |
| **Xuất cue…** | Ctrl/Cmd+Shift+E | Xem [Xuất cue](#xuất-cue). |
| **Lưu template…** | | Lưu các loại cue của dự án thành một [template](#template). |
| **Nạp template…** | | Thêm các loại cue của một template mà dự án chưa có. |
| **Xuất file âm thanh: chỉ LTC…**, **Xuất file âm thanh: LTC bên trái…**, **Xuất file âm thanh: LTC bên phải…** | | Xem [Xuất file âm thanh có LTC](#xuất-file-âm-thanh-có-ltc). |
| **Đóng dự án** | | Quay về màn hình khởi động. |

Trong Show Mode, **Sửa mọi track…**, **Nhập cue…** và **Nạp template…** bị tắt. Khi track
đang chọn không có nhạc để phát, ba mục **Xuất file âm thanh** bị tắt, kèm dòng
*Xuất file âm thanh cần một track có nhạc để phát.* bên dưới.

Nếu còn thay đổi chưa lưu khi bạn tạo, mở hay đóng dự án, hoặc đóng cửa sổ, Cuebo hỏi
**Lưu thay đổi của …?** với ba nút **Lưu**, **Không lưu** và **Hủy**.

### Mang dự án sang máy khác

Để file dự án và các file nhạc trong cùng một thư mục (nhạc có thể nằm trong thư mục
con) rồi chép cả thư mục. Cuebo tìm từng file nhạc theo vị trí tương đối so với file dự
án trước, sau đó mới tìm theo đường dẫn đầy đủ lúc bạn lưu lần cuối.

Nếu vẫn không thấy file, track vẫn nằm trong dự án và báo là thiếu file. Xem
[Track báo không tìm thấy file nhạc](#track-báo-không-tìm-thấy-file-nhạc).

## Track

Một track là một bản nhạc, có frame rate, offset timecode và pre-roll riêng.

### Thêm track

- **Khi đã mở một dự án, thả file nhạc vào cửa sổ.** Mỗi file thành một track, xếp theo
  tên file, lấy tên file làm tên track. File không phải nhạc bị bỏ qua, và có một thông báo cho biết bỏ
  qua bao nhiêu file.
- Hoặc chọn **Track mới** (Ctrl/Cmd+N), đặt tên, rồi chọn file bằng **Chọn file…**.

Cuebo đọc được wav (PCM), mp3, flac, m4a (AAC), aac và ogg (Vorbis). Các loại âm thanh
khác nằm trong những file này, như Opus hay Apple Lossless, thì chưa đọc được.

Track mới nhận frame rate và pre-roll mặc định trong phần [Cài đặt](#cài-đặt).

### Chọn, đổi tên, sắp xếp

- Bấm vào một track để chọn. Dạng sóng, thông tin và đồng hồ đổi theo. Phím `<` và `>`
  chọn track trước và track sau.
- Bấm đúp vào tên track để đổi tên tại chỗ.
- Kéo track lên hoặc xuống để đổi thứ tự.

### Sửa track

Chọn một track, rồi bấm **Sửa** ở cuối danh sách track (hoặc Ctrl/Cmd+E) để mở hộp
thoại track:

| Trường | Ghi chú |
|---|---|
| **Tên** | |
| **File nhạc** | **Chọn file…** trỏ track sang file khác. Thanh trượt *Âm lượng file chính* đặt âm lượng của nhạc, từ −∞ tới 0 dB (xem [Khe Media 2 và Media 3 của track](#khe-media-2-và-media-3-của-track)). |
| **Màu** | Màu của ô đánh dấu và dạng sóng của track. |
| **Frame rate** | 24, 25, 29.97 drop-frame hoặc 30. |
| **Offset** | Timecode của mẫu âm thanh đầu tiên, viết theo dạng `HH:MM:SS:FF`. |
| **Pre-roll (giây)** | Từ 0 đến 3600. |
| **LTC trong file** | *Không có*, hoặc *Kênh n* khi file có LTC. **Đọc LTC…** mở [hộp LTC](#file-có-ltc-ghi-sẵn); **Dùng lại kênh này làm nhạc** đưa kênh trở lại vào nhạc. |
| **Khi hết track** | *Theo Cài đặt* (kèm lựa chọn nó đang chỉ tới), *Dừng*, *Phát track kế* hoặc *Chuyển sang track kế rồi chờ*. Xem [Khi hết track](#khi-hết-track). |
| **Media 2**, **Media 3** | Một file audio hay video, **Offset (giây)**, thanh trượt âm lượng, **Tắt tiếng** và, với video, **Hiện** của nó. Xem [Khe Media 2 và Media 3 của track](#khe-media-2-và-media-3-của-track). |

**Xóa track** nằm ở cuối hộp thoại này và hỏi lại trước khi xóa. Xóa rồi vẫn undo được.
**Nhân đôi track** thêm một bản sao của track, cùng các cue của nó, ngay sau track gốc và
mở bản sao, tên là "*tên* (bản sao)". **Track trước** và **Track sau** giữ những gì bạn
đã sửa rồi mở track ở trên hoặc ở dưới, nên có thể đi qua mọi track mà không phải đóng
hộp thoại. Ba nút này chờ khi một trường đang có giá trị Cuebo không nhận.
**⋯ › Sửa mọi track…** trong menu dự án (trên macOS còn có **Track › Edit All Tracks…** ở
thanh menu) mở hộp thoại ở track đầu tiên, dù đang chọn track nào, để đi qua hết bằng
**Track sau**. Lệnh không có phím. Trong menu dự án, mục này bị tắt khi chưa có track hoặc khi
Show Mode bật. Mục ở menu macOS thì lúc nào cũng bấm được, nhưng không làm gì khi chưa có
track, khi Show Mode bật, hoặc khi đang mở một hộp thoại.

## Frame rate, offset và pre-roll

- **Frame rate** là tốc độ khung của timecode mà track sẽ phát. 29.97 là drop-frame:
  hai số khung `00` và `01` bị bỏ ở đầu mỗi phút, trừ các phút chia hết cho mười, để
  timecode không lệch so với đồng hồ thật. Cuebo không nhận offset rơi vào số khung bị
  bỏ.
- **Offset** là timecode tại mẫu âm thanh đầu tiên. Một thói quen phổ biến là mỗi bài
  một giờ: `01:00:00:00` cho bài đầu, `02:00:00:00` cho bài thứ hai, để bàn điều khiển
  phân biệt các bài theo số giờ.
- **Pre-roll** là khoảng thời gian thêm vào trước khi nhạc bắt đầu. Trong pre-roll
  timecode đã chạy, đếm dần lên tới offset, để thiết bị nhận kịp bắt nhịp trước khi nhạc
  vào. Phần pre-roll được tô mờ trên dạng sóng.

Đổi frame rate của một track thì offset giữ nguyên timecode đã viết (`01:00:00:00` vẫn
là `01:00:00:00`). Nếu số khung đó không có ở frame rate mới, offset chuyển sang số
khung gần nhất có thật.

Timecode chạy từ `00:00:00:00` tới khung cuối của `23:59:59` rồi quay về không. Vì thế
pre-roll đứng trước offset `00:00:00:00` sẽ hiện các giá trị ngay dưới 24 giờ.

## File có LTC ghi sẵn

Có file âm thanh mang timecode dưới dạng LTC trên một kênh, còn nhạc ở kênh kia (file làm cho
một show, hoặc stem từ hệ thống khác). Cuebo tìm được LTC đó và lấy frame rate và offset của
track từ nó.

Khi bạn thêm file âm thanh (thả vào cửa sổ), Cuebo hỏi một câu cho cả lượt. File thả thêm lúc câu hỏi còn mở được gộp vào, xếp theo tên:
**Media này có LTC ghi sẵn không?** **Không có LTC** là mặc định: nút này có focus, nhấn Enter
hay Escape là chọn nó, và các track được thêm như thường. **Có LTC** thêm các track trong một
bước, rồi mở hộp timecode đúng cho những track đó. Hộp **Track mới** cũng hỏi như vậy, với **Không có LTC** và **Có LTC** ở mục *LTC trong file*, sau khi đã chọn file.

Nếu bạn đã chọn **Không có LTC** mà 30 giây đầu của file vẫn có LTC, chi tiết track ghi
*Kênh n có LTC: HH:MM:SS:FF, nn fps*, là timecode ở đầu file, kèm nút
**Dùng timecode này…**. Ở frame rate Cuebo không có, dòng đó ghi
*Kênh n có LTC nn fps, không phải frame rate Cuebo có*. (Kênh đánh số từ 1.) Dòng này không
hiện khi bật Show Mode, hay khi kênh đã được tách khỏi nhạc. Hộp đó cũng mở từ nút
**Đọc LTC…** của track.

Hộp **Timecode trong file** đọc từng file và có một dòng cho mỗi track. Nó thôi đọc một file
khi 60 giây đầu không có LTC:

- tên track, kênh, timecode ở mẫu đầu tiên của file, là **Offset** mà Cuebo gợi ý, và frame
  rate đo được. Nếu LTC bắt đầu sau một đoạn im trong phút đầu đó, Cuebo đếm lùi về đầu
  file; file có LTC bắt đầu sau khoảng 60 giây thì ghi *Không thấy LTC*. Dòng được tích sẵn
  chỉ khi có đúng một kênh LTC, ở frame rate Cuebo có, chạy liền một mạch. File không có LTC
  ghi *Không thấy LTC* và không tích được.
- **Tắt kênh LTC khỏi nhạc và dạng sóng** được tích sẵn, chung cho mọi dòng. Kênh đó khi ấy
  không còn được phát, vẽ, hay ghi vào file âm thanh xuất. File mà mọi kênh đều là LTC thì
  không còn nhạc, và track phát im lặng với cùng độ dài.
- **Áp dụng** đặt frame rate, offset và kênh của mọi dòng đã tích cùng lúc, trong một bước. Cue
  giữ nguyên chỗ trong bản nhạc; timecode của cue đi theo offset mới. **Undo** trả lại tất cả. Đóng hộp thì không đặt gì; file đang đọc dở
  hay track bị xóa trong lúc đó thì bị bỏ qua.

Hộp thoại cảnh báo khi:

- timecode **nhảy**: *Timecode nhảy ở m:ss*. LTC không chạy liền một mạch, và offset chỉ đúng
  cho đoạn trước chỗ nhảy.
- LTC **rớt rồi trở lại đúng chỗ**. Đây chỉ là ghi chú: offset vẫn đúng.
- biên khung của LTC không trùng biên khung của Cuebo, lệch hơn nửa mili giây (*Biên khung của
  LTC lệch … ms*). LTC Cuebo tự phát cho track sẽ sớm hoặc muộn một phần khung so với LTC trong
  file.
- frame rate **không được hỗ trợ** (23.976, hoặc 29.97 không drop-frame): *… fps không phải
  frame rate Cuebo có*. Khi đó Cuebo không đổi frame rate hay offset, chỉ cho tách kênh khỏi
  nhạc. Nếu bỏ tích **Tắt kênh LTC khỏi nhạc và dạng sóng**, hộp ghi thêm
  *Khi giữ kênh LTC, Áp dụng không đổi gì ở file này.*
- **mọi kênh đều là LTC**: nhạc sẽ im.

Cuebo không phát lại LTC có trong file. LTC, MIDI Timecode và Art-Net mà nó gửi được tạo từ
offset của track, như với mọi track. Muốn dò lại, mở track và bấm **Đọc LTC…**; muốn đưa kênh
trở lại làm nhạc, bấm **Dùng lại kênh này làm nhạc**.

## Dạng sóng

| Muốn | Làm thế này |
|---|---|
| Dời kim phát | Bấm vào dạng sóng. Kim phát rơi vào khung gần nhất. Kéo dọc thước timecode để dời kim phát. |
| Cuộn ngang | Lăn con lăn chuột, hoặc vuốt ngang trên bàn di. |
| Zoom | Giữ Alt (Option trên Mac) hoặc Ctrl (Control trên Mac, không phải Cmd) rồi lăn con lăn, hoặc chụm hai ngón. Điểm dưới con trỏ đứng yên. |
| Xem trọn track | Bấm đúp vào thước timecode. |

Dải nằm dưới dạng sóng là cả track. Cái khung trên dải là phần bạn đang thấy ở trên: kéo
khung để cuộn, kéo hai mép khung để zoom, hoặc bấm ra ngoài khung để đưa vùng nhìn tới
đó.

Khi track đang phát, vùng nhìn chạy theo kim phát. Nếu bạn tự cuộn hoặc zoom, vùng nhìn
thôi chạy theo cho tới khi kim phát quay lại trong tầm nhìn hoặc bạn bấm Phát lần nữa.

Khi zoom thật gần, dạng sóng vẽ chính các mẫu âm thanh, đọc từ file khi vùng nhìn đứng yên
một lát; ở mức zoom sâu nhất nó là một đường nối từng mẫu. Trong lúc chờ, và với file không
đọc được mẫu tại chỗ, nó vẫn vẽ hình thô như ở mức zoom xa hơn.

## Phát và đồng hồ timecode

Bấm Phát thì track đang chọn được phát qua thiết bị âm thanh chọn trong
[Cài đặt > Đầu ra âm thanh](#đầu-ra-âm-thanh), và timecode được gửi ra các đường ra đang
bật; xem [Âm thanh và timecode ra](#âm-thanh-và-timecode-ra). Không có thiết bị âm thanh
thì kim phát và timecode vẫn chạy, trong im lặng, và thanh dưới cùng ghi
*Không có thiết bị âm thanh: đang phát im lặng*. Cũng ở chỗ đó, thanh dưới cùng báo khi thiết bị
đã ngắt hay không mở được (xem [Khi thiết bị âm thanh mất](#khi-thiết-bị-âm-thanh-mất)),
khi nhạc đang được chuẩn bị, và khi file, cache hay timecode vào có trục trặc.

| Nút | Phím tắt | Tác dụng |
|---|---|---|
| **Về đầu** | `,` | Đưa kim phát về đầu track: đầu pre-roll, nếu track có pre-roll. |
| **Về cuối** | `.` | Đưa kim phát về cuối track. |
| **Phát** / **Tạm dừng** | Space | |
| **Quay về điểm bắt đầu khi dừng** | `R` | Khi bật, tạm dừng sẽ đưa kim phát về chỗ đã bắt đầu phát. Track chạy hết cũng vậy, trừ khi nó giao sang track kế (xem [Khi hết track](#khi-hết-track)). |
| **Vòng lặp A–B** | `\` | Bật hay tắt vòng lặp; xem [Vòng lặp A–B](#vòng-lặp-ab). |
| Thanh **Vị trí** | | Kéo để đi trong track. Bên trái là thời gian đã qua, bên phải là thời gian còn lại. |

Bấm Phát khi đang ở cuối track thì track phát lại từ đầu. Chọn track khác trong lúc đang
phát thì phát dừng: track mới được nạp ở trạng thái dừng, và bấm Phát để phát nó. Chỉ lần
chuyển ở cuối track (xem [Khi hết track](#khi-hết-track)) mới phát tiếp. Chọn track khác thì
kim phát về đầu track đó; nếu tắt **Về đầu track khi đổi track** trong [Cài đặt](#cài-đặt),
kim phát giữ nguyên thời điểm, đặt vào khung gần nhất, hoặc về cuối nếu track mới ngắn hơn.

Đồng hồ **Timecode** hiện timecode tại kim phát: offset của track cộng với thời gian
tính từ mẫu âm thanh đầu tiên, theo frame rate của track.

Dưới đồng hồ, **Cue trước** là thời gian từ cue vừa qua (`-2.9s`) và **Cue kế** là thời gian
tới cue kế (`1.1s`); dấu gạch nghĩa là không có. Phía trên thông tin track, cue kế được
ghi đủ loại, số và nhãn, kèm số đếm ngược đủ lớn để đọc từ xa. Trong năm giây cuối, số đếm
mang màu của loại cue. Cả hai đếm theo các cue đang hiện trong bảng, nên khi solo chỉ các
loại được solo được tính. Tắt chúng bằng **Đếm tới cue kế và từ cue trước** trong Cài đặt > Cue.

### Vòng lặp A–B

Vòng lặp A–B phát đi phát lại một đoạn của track, để tập. Nó thuộc về track đã nạp để phát,
thường là track đang chọn.

| Muốn | Làm thế này |
|---|---|
| Đặt đầu vòng lặp (A) | Nhấn `[`. |
| Đặt cuối vòng lặp (B) | Nhấn `]`. |
| Bật hay tắt vòng lặp | Nhấn `\`, hoặc bấm nút vòng lặp ở thanh dưới cùng, ngay sau **Quay về điểm bắt đầu khi dừng**. Nút sáng khi vòng lặp đang chạy. |
| Dời A hay B | Kéo mép trái hay mép phải của vòng lặp trên thước. |

- `[` và `]` đặt điểm ở đầu khung hình chứa kim phát; trong pre-roll thì ở đầu nhạc. Đặt
  điểm không tự bật vòng lặp.
- Không có A thì vòng lặp bắt đầu ở đầu nhạc; không có B thì kết thúc ở cuối track; không có
  cả hai thì là cả track. B nằm trước A thì hai điểm đổi chỗ, kéo một mép qua mép kia cũng vậy.
- Vòng lặp dài ít nhất một khung hình và luôn nằm trong track.
- Trên thước, vòng lặp là một dải nhạt, đậm hơn khi đang chạy. Mép của nó bám vào ranh giới
  khung hình. Bấm vào trong dải thì kim phát dời tới đó, như bấm vào thước.
- Khi vòng lặp bật và kim phát tới B, nó nhảy về A, đúng mẫu, không fade. Có thể có tiếng
  click, như khi dời kim phát. Phát từ trước A thì chạy tới B rồi mới lặp; phát từ sau B thì
  chạy tiếp tới hết mà không lặp. Trong lúc lặp, track không bao giờ chạy tới cuối, nên
  [việc track làm khi hết](#khi-hết-track) không xảy ra.
- Timecode nhảy về theo nhạc mỗi vòng: LTC, MIDI Timecode và Art-Net về A, như sau một lần dời
  kim phát. Thông điệp OSC của các cue trong vòng lặp được gửi lại mỗi vòng, theo luật nhảy
  lùi (xem [Khi nào thông điệp đi](#khi-nào-thông-điệp-đi)).
- Mỗi track giữ A, B và trạng thái bật tắt của riêng nó trong lúc Cuebo chạy. Vòng lặp không
  được lưu vào dự án và không là một bước undo; khởi động lại Cuebo thì nó mất.
- **Show Mode** tắt mọi vòng lặp ngay, nhạc vẫn phát tiếp. Trong lúc Show Mode bật, phím, nút,
  mép và lệnh OSC của vòng lặp không làm gì. A và B vẫn được giữ: thôi Show Mode rồi nhấn `\`
  là lặp lại được.
- **Chase** tắt mọi vòng lặp khi bắt đầu. Trong lúc chạy theo, nút bị mờ và báo vòng lặp đang
  tắt, còn phím, mép và lệnh OSC không làm gì. Thôi chạy theo thì vòng lặp vẫn tắt; bạn tự
  bật lại.
- Qua OSC, `/cuebo/abloop` và `/cuebo/abloop/set` làm được các việc này; xem
  [Lệnh từ máy khác](#lệnh-từ-máy-khác).

### Timeline Breakdown

Nhấn Mod+T để đặt Timeline Breakdown vào chỗ thông tin track: mỗi loại cue đang hiện một
làn, theo thứ tự của thanh loại cue, mỗi cue của loại đó là một vạch thẳng hàng với ghim của
nó trên dạng sóng. Các làn đi theo dạng sóng khi bạn zoom và cuộn, và kim phát chạy qua
chúng. Bấm vào một vạch để chọn cue đó và đưa kim phát tới nó. Kéo trên chỗ trống của các
làn để chọn bằng khung như trên dạng sóng: chỉ cue ở các làn khung chạm được chọn, và Shift
cộng thêm. Bấm vào chỗ trống của một làn thì không có gì xảy ra. Khi solo, chỉ các loại được solo có làn. Nhấn Mod+T lần nữa để quay lại thông tin track.

### Chiều cao dạng sóng

Kéo mép giữa dạng sóng và phần bên dưới để chia chiều cao; dạng sóng chiếm từ 30 % tới
80 %. Bạn cũng có thể bấm vào mép đó rồi nhấn ↑ hoặc ↓. Cuebo nhớ tỉ lệ này.

### Độ rộng bảng cue

Kéo mép giữa dạng sóng và bảng bên phải để đổi độ rộng bảng; bảng rộng từ 300 tới 720 px.
Bạn cũng có thể bấm vào mép đó rồi nhấn ← hoặc →. Cuebo nhớ độ rộng này. Khi cửa sổ hẹp,
bảng hẹp hơn vì dạng sóng luôn giữ ít nhất 400 px.

## Âm thanh và timecode ra

Cuebo phát nhạc của track đang chọn qua một thiết bị âm thanh (khe 1), và qua tối đa hai
thiết bị nữa khi bạn muốn (xem *Ba khe thiết bị*), và gửi timecode theo ba đường, cả ba
chạy cùng lúc được:

- **LTC** là một tín hiệu âm thanh trên một kênh của cùng thiết bị với nhạc, nên luôn khớp
  với nhạc tới từng mẫu. Nó cũng đi ra được thiết bị thứ hai hay thứ ba, có hay không có
  nhạc (xem *Ba khe thiết bị*).
- **MIDI Timecode** (MTC) đi ra một cổng MIDI. Lúc đầu nó tắt.
- **Art-Net timecode** đi qua mạng. Lúc đầu nó tắt, và khi nó tắt Cuebo không gửi gói mạng
  nào.

### Đầu ra âm thanh

**Cài đặt > Đầu ra âm thanh** chọn thiết bị và việc mỗi kênh của thiết bị phát gì.
Ctrl+Shift+, (Cmd+Shift+, trên Mac) mở Cài đặt ở đúng mục này.

- **Thiết bị ra:** **Mặc định của hệ điều hành** đi theo thiết bị mà hệ điều hành đang dùng;
  hoặc chọn một thiết bị trong danh sách, ghi dạng *tên (N kênh)*. Thiết bị bạn đã chọn
  trước đó mà giờ không cắm vẫn nằm trong danh sách, ghi *tên (chưa kết nối)*. **Làm mới**
  đọc lại danh sách, khi bạn cắm thiết bị trong lúc Cài đặt đang mở. Cuebo tự mở thiết bị bạn
  đã chọn khi nó được cắm vào, không cần **Làm mới** (xem
  [Khi thiết bị âm thanh mất](#khi-thiết-bị-âm-thanh-mất)).
- Dòng bên dưới cho biết đang dùng thiết bị nào: *Đang dùng: tên, N kênh, tần số Hz*, hoặc
  vì sao không có: *Chưa kết nối · đang chờ tên*, *Không mở được thiết bị · Cuebo thử lại mỗi
  giây*, hay *Không có thiết bị âm thanh · Cuebo mở thiết bị khi được cắm vào*. Trỏ vào thì
  hiện lý do. Trong lúc Cuebo đang mở một thiết bị vừa trở lại khi đang phát, dòng này ghi
  *Đang kết nối · tên*: có thiết bị, như Bluetooth, cần vài trăm ms mới chạy. Cuebo chờ tối
  đa 2 giây, quá thì thả ra rồi thử lại. Không cần làm gì; nếu dòng này cứ hiện lại, hãy xem
  thiết bị hay dây cáp.
- **Các kênh:** mỗi kênh của thiết bị đang dùng một dòng, **Kênh 1**, **Kênh 2**…, mỗi dòng
  chọn một trong **Tắt**, **Nhạc Track kênh trái**, **Nhạc Track kênh phải**,
  **Nhạc Track mono** hoặc **LTC**. Các dòng này chỉ có khi đang dùng một thiết bị, và
  Cuebo nhớ chúng cho từng thiết bị. Thiết bị một kênh bắt đầu với **Nhạc Track mono**;
  thiết bị từ hai kênh trở lên bắt đầu với **Nhạc Track kênh trái** ở kênh 1,
  **Nhạc Track kênh phải** ở kênh 2 và **Tắt** ở các kênh còn lại. Cuebo dùng tối đa 64
  kênh: với thiết bị có nhiều hơn, trang ghi *Các kênh sau kênh 64 không dùng được.* Kênh
  nào định tuyến đã lưu không có thì hiện **Tắt**.
- **Đặt lại mặc định** trả về **Mặc định của hệ điều hành**, trả các kênh của thiết bị đang
  dùng về mặc định (các kênh của thiết bị khác giữ nguyên) và đặt âm lượng nhạc về 0 dB.

Hai cách đấu thường gặp:

| Thiết bị | Các kênh | Kết quả |
|---|---|---|
| Laptop hoặc card stereo (2 kênh) | Kênh 1 **Nhạc Track mono**, Kênh 2 **LTC** | Nhạc, gộp mono, ra cổng trái; LTC ra cổng phải, cắm vào cổng timecode của bàn điều khiển. |
| Card nhiều cổng ra (ví dụ 4) | Kênh 1 **Nhạc Track kênh trái**, Kênh 2 **Nhạc Track kênh phải**, Kênh 3 **LTC**, Kênh 4 **Tắt** | Nhạc stereo ra cổng 1 và 2; LTC riêng ở cổng 3. |

### Ba khe thiết bị

*Chưa thử trên máy thật.*

**Cài đặt > Đầu ra âm thanh** có ba khe: **Khe 1**, **Khe 2** và **Khe 3**. Mỗi khe có một
thiết bị và một công tắc, **Dùng khe 2** và **Dùng khe 3**.

- **Khe 1** là thiết bị ở mục trên. Nó phát nhạc và giữ đồng hồ: mọi thứ khác chạy theo nó.
- **Khe 2 và khe 3** phát LTC, và cả nhạc khi bạn muốn. Mỗi khe có **Thiết bị khe 2** (hay
  **Thiết bị khe 3**), công tắc **Phát nhạc**, lúc đầu tắt, mỗi kênh một dòng (**Kênh 1**,
  **Kênh 2**…) và **Độ trễ khe 2 (ms)** (hay **Độ trễ khe 3 (ms)**). Chọn thiết bị, bật khe,
  rồi đặt các kênh. Các kênh của một thiết bị được nhớ theo tên thiết bị, như khe 1.
  - Khi **Phát nhạc** tắt, mỗi kênh là **Tắt** hoặc **LTC**, như trước. Đổi một kênh vẫn giữ
    các kênh khác đã lưu cho thiết bị đó: các kênh được lưu theo tên thiết bị, và dùng chung
    với khe 1.
  - Khi **Phát nhạc** bật, mỗi kênh chọn được đủ năm nguồn của khe 1: **Tắt**, **Nhạc Track
    kênh trái**, **Nhạc Track kênh phải**, **Nhạc Track mono** hoặc **LTC**. Các dòng hiện lại
    những gì đã lưu cho thiết bị đó; kênh chưa lưu gì là **Tắt**.
- Nhạc ở khe 2 hay 3 đúng là thứ khe 1 phát: âm lượng **OUT**, các fade, vòng lặp A–B, và
  tiếng của Media 2 và Media 3. Để bám theo khe 1, vốn có đồng hồ riêng, Cuebo phát nó nhanh
  hay chậm vài trăm phần triệu, quá nhỏ để nghe ra là đổi cao độ. Nhạc ở khe 1 không bị đổi
  chút nào, y nguyên từng bit.
- Nhạc được lấy từ khe 1 sau khi trộn, trước bảng kênh của khe 1: khe 1
  có thể chỉ mang LTC trong khi khe 2 phát nhạc. Âm lượng **OUT** áp cho cả khe 2 và 3; khe
  không có âm lượng riêng. Cuebo luôn bám khe 1 bằng cách resample nhạc: không có cài đặt nào
  để dời nhạc theo từng mẫu thay vào đó.
- Khe 2 và khe 3 không dùng chung một thiết bị: thiết bị của khe kia có trong danh sách, ghi
  *tên (khe n đang dùng)*, và không chọn được. File cài đặt có hai khe bật trên cùng một thiết
  bị thì khe 3 bị tắt, giữ nguyên thiết bị và độ trễ.
- LTC ở khe 2 và 3 vẫn khớp với nhạc dù các thiết bị có đồng hồ riêng. Cuebo không đổi tốc
  độ nhạc ở khe 1; nó dời LTC đúng một mẫu khi hai đồng hồ đã trôi lệch tới mức đó, như
  trước, kể cả ở khe đang phát nhạc.
- Các khe được lưu trong cài đặt của máy này, không lưu trong dự án.
- MTC, Art-Net và chạy theo timecode vẫn bám khe 1, như trước.

**Độ trễ khe 2 (ms)** và **Độ trễ khe 3 (ms)** từ −250 tới 250, ban đầu là 0. Trước đây hai ô
này tên là *Độ trễ LTC khe 2 (ms)* và *Độ trễ LTC khe 3 (ms)*, và nay mỗi ô dời cả nhạc
lẫn LTC của khe mình. Hệ điều hành báo một thiết bị mất
bao lâu để phát âm thanh, và có thiết bị báo sai. Số dương phát khe đó muộn hơn, số âm sớm
hơn. Hãy đặt theo số đo (xem dưới), đừng đoán.

**Khi một khe phát nhạc chậm hơn khe 1.** Một thiết bị mất lâu hơn khe 1 để phát âm thanh
(tính cả độ trễ của nó) sẽ phát nhạc muộn. Khi đó mọi đầu ra của Cuebo chờ thêm một chút,
cùng một khoảng cho tất cả, để khe này theo kịp. Cuebo tự tính khoảng đó (dưới đây gọi là D),
tối đa 500 ms, và
Cài đặt > Đầu ra âm thanh ghi *Mọi đầu ra trễ thêm N ms để khe 2 và 3 theo kịp.* khi nó lớn
hơn 0. Khe 1, LTC của mọi khe, MTC,
Art-Net, các thông điệp OSC và video đều dời cùng khoảng đó, nên vẫn khớp nhau; chỉ thời
gian từ lúc bấm Phát tới lúc nghe nhạc dài thêm chừng ấy.

**Khi nào D đổi.** D chỉ đổi lúc không có gì kêu: khi transport dừng,
khi tạm dừng đã phát hết tiếng cuối, hay khi chạy theo timecode đang giữ transport chờ
timecode. Khi nhạc đang phát, D không bao giờ đổi. D đầu tiên lấy từ độ trễ các thiết bị báo,
ngay khi khe 1 và khe đó đều đã chạy. Sau đó, mỗi lần im (một lần dừng, hay
một lần tạm dừng đã phát hết tiếng), Cuebo đo xem mỗi khe còn dư bao nhiêu rồi đặt lại D, tăng
hay giảm. Khi không còn khe nào
phát nhạc, D giữ nguyên tới lần im kế rồi về 0.

**Mọi thứ nghe trễ đi D.** Khi D lớn hơn 0, mọi lệnh transport nghe trễ đi D: Phát, Tạm dừng,
Dừng, dời kim phát, **Tới cue**, một lần nhảy của vòng lặp A–B. Tạm dừng hiện là đã dừng ngay,
trong khi nhạc còn kêu thêm tới D. Bấm Phát lại trước khi phần đó kêu hết thì D mới chờ tới
lần im sau.

**Khi một khe không theo kịp.** Khi đang phát, nếu khe 2 hay 3 còn dư
dưới 3 ms nhạc suốt nửa giây, bị hụt một đoạn, hay phải bắt đầu lại ba lần trong một giây,
nhạc của khe đó fade ra và LTC của nó vẫn chạy; một lần hụt ngắn thì chưa đủ. Dưới khe, đang
bật **Phát nhạc**, có một dòng ghi *Nhạc khe n tắt tiếng cho tới khi độ trễ chung (đang là
N ms) đủ cho thiết bị này, sớm nhất là ở lần dừng kế · LTC vẫn chạy* khi nhạc đang phát, và *Nhạc bị tắt tiếng: thiết bị này không theo kịp khe 1 ·
LTC vẫn chạy* khi nhạc không phát. Nhạc không tự vào lại khi đang phát: tới lần im kế Cuebo tăng D cho khe vừa, và nhạc vào
lại ở lần Phát kế. Khe cần hơn 500 ms thì vẫn im, còn khe kia vẫn phát. Khe 1 không bị ảnh
hưởng.

Có hai trường hợp một khe im suốt cả bài: show không bao giờ dừng, đi
liền từ track này sang track kế hay quanh vòng lặp A–B, nên không có lần im nào để tăng D; và
bấm Phát rất sớm sau khi khe mở, trước khi kịp tính D, mà D đang có không đủ. Hãy dừng một
lần rồi bấm Phát lại.

**Bật nhạc khi đang phát.** Khe được bật **Phát nhạc**, hay được mở, khi
nhạc đang phát thì bắt đầu im và chờ. Nếu D đang có đủ chỗ cho nó suốt một giây, nhạc của nó
fade vào, khoảng một giây sau; sau 3 giây mà chưa vào thì nó im tới lần dừng kế, như trên.
Trong lúc chờ, dòng dưới khe ghi *Nhạc khe n vào sau khoảng một giây, hoặc ở lần dừng kế nếu
thiết bị này cần độ trễ lớn hơn · LTC vẫn chạy*. Tắt **Phát nhạc** khi đang phát thì nhạc của
khe đó fade ra, và đặt kênh nhạc cuối cùng của khe là **Tắt** hay **LTC** cũng vậy. Khe bật
**Phát nhạc** mà không có kênh nào là **Nhạc Track kênh trái**, **kênh phải** hay **mono** thì
không phát nhạc; dòng dưới khe ghi *Khe n không phát nhạc: đặt một kênh của khe là Nhạc Track
kênh trái, kênh phải hoặc mono*.

**Timestamp bị rung.** Cuebo bám khe 1 theo thời điểm các thiết bị ghi cho
mỗi bộ đệm. Khi các thời điểm đó rung ±1 ms, như trên WASAPI và với vài driver USB, nhạc của
khe lệch khe 1 trong khoảng 3 mẫu, và tốc độ lệch trong khoảng 14 phần triệu, theo số đo trên một đồng hồ giả lập.

**Ví dụ: tai nghe.** Nhạc phát ra loa chính qua khe 1. Một interface USB nhỏ cho tai nghe
của người vận hành là khe 2, bật **Phát nhạc**, hai kênh đặt là **Nhạc Track kênh trái** và
**Nhạc Track kênh phải**. Nếu tai nghe sớm hay muộn hơn loa một chút, hãy đặt **Độ trễ khe 2
(ms)** theo số đo.

Dòng dưới mỗi khe cho biết khe đang làm gì:

| Dòng | Nghĩa | Việc cần làm |
|---|---|---|
| *Không có thiết bị* | Khe chưa chọn thiết bị. | Chọn một thiết bị ở **Thiết bị khe n**. |
| *Đã kết nối · N kênh ra* | Thiết bị đang mở và phát LTC ở các kênh **LTC**, và phát nhạc ở các kênh **Nhạc Track kênh trái**, **Nhạc Track kênh phải** và **Nhạc Track mono** khi **Phát nhạc** bật. | Không cần làm gì. |
| *Nhạc khe n tắt tiếng cho tới khi độ trễ chung (đang là N ms) đủ cho thiết bị này, sớm nhất là ở lần dừng kế · LTC vẫn chạy* | **Phát nhạc** đang bật, nhưng khe không còn đủ nhạc dư khi đang phát. Khe im tới khi transport dừng; lúc đó Cuebo tăng độ trễ chung của mọi đầu ra, và nhạc vào lại ở lần Phát kế. | Dừng khi bài cho phép, rồi bấm Phát lại. |
| *Nhạc bị tắt tiếng: thiết bị này không theo kịp khe 1 · LTC vẫn chạy* | Như trên, khi nhạc không phát. Dòng này còn lại sau lần dừng khi khe cần hơn 500 ms. | Chọn thiết bị nhanh hơn cho khe, hoặc xem lại **Độ trễ khe n (ms)**. |
| *Chưa kết nối · lần cuối thấy với N kênh* | Thiết bị đã chạy rồi biến mất. Cuebo tìm tên nó mỗi giây và mở nó khi nó trở lại. Các kênh bạn đặt vẫn được giữ. | Cắm lại thiết bị, hoặc tự chọn thiết bị khác. Cuebo không bao giờ tự chọn thiết bị khác thay bạn. |
| *Chưa kết nối* | Như trên, nhưng không có số kênh để hiện. | Như trên. |
| *Không mở được thiết bị · Cuebo thử lại mỗi giây* | Thiết bị đã được chọn nhưng Cuebo không mở được, ví dụ vì chương trình khác đang giữ nó hoặc nó không nhận cấu hình. Cuebo thử mở lại mỗi giây. Các kênh bạn đặt vẫn được giữ. | Đóng chương trình khác, hoặc tự chọn thiết bị khác. Cuebo không bao giờ tự chọn thiết bị khác thay bạn. |
| *Cùng thiết bị với khe 1: đặt LTC trên các kênh của nó* | Bạn chọn đúng thiết bị của khe 1. Cuebo mở nó một lần và không mở lần thứ hai. | Đặt **LTC** ở một kênh của khe 1, hoặc chọn thiết bị khác. |
| *Cùng thiết bị với khe 1, đang chạy trên tên thay cho thiết bị đã chọn: đặt LTC trên các kênh của nó* | Khe 1 đang chạy trên một thiết bị giống hệt thay cho thiết bị đã chọn. Khe gửi LTC qua khe 1 trên thiết bị đó và chờ thiết bị của nó. | Cắm lại thiết bị đã chọn, hoặc chọn thiết bị khác. |

Khe đang tắt không hiện dòng nào, trừ *Không có thiết bị* khi chưa chọn. Bên trong Cuebo,
một khe ở một trong các trạng thái *off* (tắt), *running* (đang chạy), *lost* (mất),
*failed* (lỗi) và *sameAsMusic* (trùng thiết bị nhạc). Màn hình có dòng riêng cho *lost*
(*Chưa kết nối…*) và cho *failed* (*Không mở được thiết bị…*). Ở cả hai, Cuebo xem lại mỗi
giây. Với cả hai, thanh dưới cùng báo *Thiết bị LTC đã ngắt* khi khe không phát nhạc, và
*Thiết bị khe n đã ngắt: nhạc và LTC của khe đã dừng* khi khe phát nhạc (xem dưới).

Cuebo làm gì khi thiết bị của một khe mất giữa buổi diễn: xem
[Khi thiết bị âm thanh mất](#khi-thiết-bị-âm-thanh-mất).
Trong lúc mất khe 1, nhạc của khe 2 và 3 cũng im tới khi khe 1 trở lại, và D giữ nguyên.

**Show Mode.** Đổi hay tắt khe 2 và 3 vẫn được phép trong Show Mode. Khi nhạc đang phát,
Cuebo hỏi *Đổi thiết bị LTC khi đang phát?* trước, và nói rằng timecode trên thiết bị đó có
thể ngắt trong chốc lát; nhạc ở khe 1 không bị động tới dù chọn thế nào. Khi khe phát nhạc
trước hay sau thay đổi (xem bên dưới), mọi thay đổi khi nhạc đang phát (công tắc
**Phát nhạc**, **Dùng khe n**, thiết bị, các kênh, độ trễ) thì Cuebo hỏi
*Đổi nhạc trên thiết bị này khi đang phát?* trước, với **Đổi** và **Hủy**, và nói thay đổi
đó làm gì với nhạc. Sau **Đổi**:

- nhạc bị tắt, hay bị gỡ khỏi kênh cuối cùng có nhạc, thì fade ra ngay;
- nhạc được bật, hay nhạc trên thiết bị chưa có kênh nhạc nào, thì chờ vào, như ở *Bật nhạc
  khi đang phát*;
- khe bị tắt, hay chuyển khỏi thiết bị, thì nhạc và LTC trên thiết bị đó dừng ngay; trên
  thiết bị mới, nhạc chờ vào;
- thay đổi kênh khác nghe thấy ngay; khi kênh nhạc cuối cùng chuyển sang **LTC**, LTC của nó
  vào sau khoảng 50 ms;
- độ trễ mới làm nhạc và LTC của thiết bị đó nhảy ngay sang độ trễ mới.

Một khe phát nhạc khi khe đang bật, bật **Phát nhạc**, có thiết bị khác thiết bị của khe 1,
và đưa nhạc ra ít nhất một kênh; trên thiết bị của khe 1 thì khe 1 phát nhạc. Một thay đổi hỏi
câu về nhạc khi khe phát nhạc trước hay sau thay đổi đó. Còn lại thì bật hay tắt **Phát nhạc**
không hỏi, và mọi thay đổi khác hỏi câu về LTC. Bỏ thiết bị, hay chọn một thiết bị mới mà khe
không phát nhạc trên đó thì Cuebo chỉ nói nhạc dừng; chọn thiết bị cho một khe chưa phát nhạc
thì Cuebo nói nhạc vào, và LTC khe đang phát trên thiết bị cũ, nếu có, dừng. Đổi khe 1 lúc
đang phát thì phát dừng, như trước.

**Đo độ lệch**

1. Đặt **Độ trễ khe 2 (ms)** là 0, và dùng một track có tiếng click đúng đầu khung ở khe 1,
   hoặc file của **Xuất file âm thanh: chỉ LTC…**.
2. Ghi âm đồng thời đầu ra nhạc và đầu ra LTC, trên một thiết bị thứ ba hoặc thiết bị có
   hai đầu vào, ở 48 kHz trở lên. Hoặc đưa LTC vào một máy thu có hiện độ lệch giữa đầu vào
   của nó và tín hiệu chuẩn.
3. Mở bản ghi trong phần mềm âm thanh: đo khoảng cách, tính bằng mili giây, giữa một cạnh
   khung của LTC và nhịp tương ứng của nhạc. Khoảng cách dương nghĩa là LTC trễ.
4. Điền số đối của nó vào **Độ trễ khe 2 (ms)** rồi ghi âm lại. Mục tiêu của Cuebo là cạnh
   LTC lệch nhạc không quá 1 ms, và số đo của bạn nên gần mức đó. Đo lại sau nửa giờ phát,
   vì đồng hồ của hai thiết bị trôi dần.

**Đa số show chỉ cần một thiết bị.** Một card đủ cổng ra thì chỉ cần khe 1.

### Khi thiết bị âm thanh mất

*Chưa thử trên máy thật.*

Một interface USB bị rút dây hay mất nguồn thì biến mất khỏi hệ điều hành. Thiết bị của khe 1
mất khi đang phát thì show vẫn chạy tiếp, chỉ thiếu tiếng của nó, và Cuebo tự nhận lại thiết
bị ngay khi nó trở lại.

- **Mất khe 1 khi đang phát:** show không dừng. Kim phát chạy tiếp theo đồng hồ của máy tính,
  và timecode (MTC, Art-Net, LTC của khe 2 và 3 nằm trên thiết bị riêng, không bị mở lại), các
  cue, thông điệp OSC của chúng và vòng lặp A–B cũng vậy. Độ trễ mà mọi đầu ra chờ cho khe 2
  và 3 giữ nguyên. Chỉ những gì phát trên thiết bị bị mất là im: nhạc của khe 1 và LTC trên
  các kênh của nó. Nhạc của khe 2 và 3 cũng im theo, vì nó đi theo khe 1. Dưới
  **Thiết bị ra**, khe 1 ghi *Chưa kết nối · đang chờ tên*, hoặc *Không mở được thiết bị ·
  Cuebo thử lại mỗi giây* khi thiết bị vẫn còn trong danh sách nhưng đã ngừng chạy. Với
  **Mặc định của hệ điều hành**, khi không còn thiết bị ra nào, khe ghi *Không có thiết bị âm
  thanh · Cuebo mở thiết bị khi được cắm vào*. Trỏ vào dòng đó sẽ hiện lý do. Thanh dưới cùng
  chuyển đỏ với *Thiết bị âm thanh đã ngắt: nhạc đang im lặng, timecode vẫn chạy*, cả trong
  Show Mode và với **Mặc định của hệ điều hành**. Khi khe 1 có kênh đặt là **LTC**, dòng đó
  ghi *Thiết bị âm thanh đã ngắt: nhạc và LTC trên đó đang im lặng, kim phát và timecode khác
  vẫn chạy*.
- **Thiết bị ngừng chạy:** sau 2 giây nó được coi là mất, và trong lúc đó kim phát không đứng
  yên, kể cả khi hệ điều hành vừa mở lại thiết bị mà nó không chạy. Dời kim phát (kể cả
  **Tới cue**) hay một track phát ngay trong mấy giây đó bắt đầu đúng chỗ bạn đã chọn, như thể
  tiếng vẫn được nghe: track mới từ đầu, cú nhảy đúng thời điểm đã chọn, không cộng thêm thời
  gian thiết bị đứng. Track chỉ được nạp mà chưa phát thì chờ ở đầu track, còn lần tạm dừng
  trong lúc đó thì dừng đúng chỗ đã bấm.
- **Khe 1 trở lại khi đang phát:** cắm lại đúng thiết bị đó và Cuebo tự mở nó, không cần bấm
  gì. Nhạc vào lại đúng chỗ kim phát đã tới, với một fade-in 5 ms để không nghe tiếng bụp, và
  dòng trên thanh dưới cùng tự hết. LTC trên các kênh của nó đi tiếp đúng khung. Nhạc của khe
  2 và 3 vào sau khoảng một giây, hoặc ở lần dừng kế nếu lúc đó khe chưa theo kịp. Tới khi
  thiết bị chạy, có thể mất vài trăm ms, nhất là với Bluetooth, khe 1 ghi
  *Đang kết nối · tên*; thiết bị chưa chạy sau 2 giây thì bị bỏ và được thử lại.
- **Khe 1 mất hay trở lại khi đang dừng:** không có gì đang phát nên không có gì chạy tiếp.
  Mất thì thanh dưới cùng ghi *Thiết bị âm thanh đã ngắt: bấm Phát khi thiết bị trở lại*
  (*Thiết bị âm thanh đã ngắt, LTC trên đó cũng dừng: bấm Phát khi thiết bị trở lại* khi khe 1
  có kênh đặt là **LTC**); Phát vẫn chạy kim phát và timecode, trong im lặng. Trở lại thì
  Cuebo mở thiết bị ở chỗ kim phát đang đứng.
- **Chọn một Thiết bị ra khác khi đang phát:** phát vẫn dừng như trước. Bấm Phát để chạy
  tiếp.
- **Mất khe 2 hay 3:** nhạc của khe 1 vẫn phát, các đầu ra timecode khác vẫn chạy. Khe bị mất
  dừng ngay: LTC của nó, và cả nhạc nếu **Phát nhạc** đang bật. Thanh dưới cùng chuyển đỏ, cả
  trong Show Mode, với dòng *Thiết bị LTC đã ngắt*, hoặc
  *Thiết bị khe 2 đã ngắt: nhạc và LTC của khe đã dừng* khi khe đó phát nhạc. Dòng dưới khe
  ghi *Chưa kết nối · lần cuối thấy với N kênh* (*Chưa kết nối* khi Cuebo chưa từng biết thiết
  bị có mấy kênh), hoặc *Không mở được thiết bị · Cuebo thử lại mỗi giây* khi thiết bị vẫn còn
  trong danh sách mà không mở được. Độ trễ chung giữ nguyên, cả qua lần dừng, để khe về thì
  nhạc của nó không phải chờ tới lần dừng. Khi cắm lại đúng thiết bị đó, Cuebo tự mở lại, và
  LTC đi tiếp đúng khung của chỗ nhạc đang phát, không cần bấm Play. Đang phát thì nhạc của
  khe vào lại sau khoảng một giây; nếu lúc đó khe chưa theo kịp thì nhạc im tới lần dừng kế.
  Nếu không trở lại, hãy kiểm tra dây và dòng dưới khe. Muốn bỏ độ trễ đang giữ, hãy tắt khe
  hoặc tắt **Phát nhạc**: độ trễ hạ xuống ở lần dừng kế.
- **Mất thiết bị của timecode vào:** Cuebo cũng tự mở lại đầu vào LTC khi thiết bị được cắm
  lại, đúng kênh cũ (xem
  [Chạy theo timecode từ máy khác](#chạy-theo-timecode-từ-máy-khác)).
- **Khi thiết bị trở lại,** dòng báo mất thiết bị tự tắt. Không có thông báo đã kết nối lại.
- **Log.** Mỗi lần thiết bị của một khe mất, không mở được hay trở lại, Cuebo ghi một dòng
  vào log, chỉ bằng tiếng Anh:

  | Dòng | Khi nào |
  | --- | --- |
  | `Cuebo: audio device X is not connected` | Thiết bị X của khe 1 đã mất. |
  | `Cuebo: audio device X would not open` | X có trong danh sách nhưng không mở được. |
  | `Cuebo: audio device X is back` | X đã mở lại. |
  | `Cuebo: there is no audio output device` | Khe 1 chọn **Mặc định của hệ điều hành** và hệ điều hành không có thiết bị ra nào. |
  | `Cuebo: the system default audio device would not open` | Khe 1 chọn **Mặc định của hệ điều hành**, có thiết bị trong danh sách, mà thiết bị mặc định không mở được. Khi mở được một thiết bị thì dòng log là `Cuebo: audio device X is back`, với X là thiết bị đã mở. |
  | `Cuebo: audio device X (LTC slot 2) is not connected` | Ba dòng như trên cho khe 2 hay 3, kèm số khe. |

  Chỉ ghi khi trạng thái đổi: thiết bị vẫn không mở được, thử lại mỗi giây, thì không ghi lại.
  Bật một khe mà thiết bị của nó đang thiếu thì ghi dòng *not connected* của nó một lần. Các dòng
  này vào `cuebo.log`, cả trên Windows (**Công cụ > Mở thư mục log**, xem
  [Gửi log khi báo lỗi](#gửi-log-khi-báo-lỗi)), và ra standard error khi mở Cuebo từ terminal.
- **Mở Cuebo khi chưa cắm thiết bị:** nếu thiết bị lưu trong cài đặt chưa được cắm, khe 1 ghi
  *Chưa kết nối · đang chờ tên*, và Phát vẫn chạy kim phát và timecode, trong im lặng; khi đó
  thanh dưới cùng ghi *Thiết bị âm thanh đã ngắt: nhạc đang im lặng, timecode vẫn chạy* lúc
  đang phát, và *Thiết bị âm thanh đã ngắt: bấm Phát khi thiết bị trở lại* lúc đang dừng; khi
  khe 1 có kênh đặt là **LTC** thì là *Thiết bị âm thanh đã ngắt: nhạc và LTC trên đó đang im
  lặng, kim phát và timecode khác vẫn chạy* và *Thiết bị âm thanh đã ngắt, LTC trên đó cũng
  dừng: bấm Phát khi thiết bị trở lại*. Cắm thiết bị vào thì Cuebo mở nó ngay, cả khi đang
  phát: nhạc vào đúng chỗ kim phát đã tới.
- **Mở Cuebo khi không có thiết bị nào, với Mặc định của hệ điều hành:** khe 1 ghi
  *Không có thiết bị âm thanh · Cuebo mở thiết bị khi được cắm vào*, và thanh dưới cùng ghi
  *Không có thiết bị âm thanh: đang phát im lặng*. Cắm một thiết bị vào thì Cuebo mở thiết bị
  mặc định: trên Windows và macOS khi hệ điều hành lại có thiết bị mặc định, trên Linux khi
  danh sách thiết bị đổi. Có thiết bị trong danh sách mà thiết bị mặc định không mở được thì
  khe 1 ghi *Không mở được thiết bị · Cuebo thử lại mỗi giây* và thanh dưới cùng ghi
  *Không mở được thiết bị âm thanh: đang phát im lặng*; Cuebo thử lại mỗi giây trên Windows và
  macOS, còn trên Linux thì mỗi lần danh sách thiết bị đổi.
- **Linux, Mặc định của hệ điều hành, thiết bị cắm lại rất nhanh:** nếu thiết bị mặc định mất
  rồi có lại trong danh sách trong vòng khoảng một giây, trước khi Cuebo xem danh sách, thì
  sau đó danh sách không đổi nữa, nên khe 1 có thể đứng ở *Không mở được thiết bị · Cuebo thử
  lại mỗi giây* (hay ở *Không có thiết bị âm thanh · Cuebo mở thiết bị khi được cắm vào*) mà
  không mở nó. Hãy bấm Phát, lúc đó Cuebo thử thiết bị thêm một lần, hoặc
  chọn một **Thiết bị ra** khác rồi chọn lại **Mặc định của hệ điều hành**.
- **Mặc định của hệ điều hành:** khi khe 1 chọn **Mặc định của hệ điều hành**, thiết bị mặc
  định của hệ điều hành đổi (cắm tai nghe, bật màn HDMI) thì Cuebo mở thiết bị mặc định mới
  ngay, không chờ lượt dò kế. Đang phát thì show không dừng: kim phát và timecode chạy tiếp,
  và nhạc vào trên thiết bị mới đúng chỗ kim phát đã tới. Thiết bị bị đổi tần số lấy mẫu trong
  lúc đang dùng cũng được mở lại ngay như vậy, ở khe 1
  hay ở khe 2, 3 (ở đó nhạc vẫn phát). Thiết bị bị đặt lại lần nữa trong vòng một giây thì
  được coi là mất và được dò lại, nên Cuebo mở nó nhiều nhất khoảng mỗi giây một lần.
- **Ngoài trường hợp đó, Cuebo không bao giờ tự đổi sang thiết bị khác,** và không bao giờ
  đổi cài đặt vì một thiết bị mất: thiết bị đã chọn và các kênh đặt cho nó vẫn được giữ.

**Cuebo tìm lại thiết bị thế nào.** Trong lúc một khe chưa có thiết bị, Cuebo xem danh sách
thiết bị mỗi giây một lần, trên một luồng riêng, và chỉ đọc danh sách, không mở thiết bị
nào; nó chỉ xem khi có khe đang thiếu thiết bị. Cuebo nhớ chính thiết bị bạn đã chọn, theo
mã mà hệ điều hành cấp cho nó, không chỉ tên của nó, nên thiết bị được tìm theo chính nó
trước, rồi theo đúng tên. Hai thiết bị trùng tên được phân biệt
bằng một hậu tố, và hậu tố có thể đổi khi cắm lại; khi đó Cuebo nhận thiết bị có cùng tên
không kèm hậu tố nếu chỉ có đúng một thiết bị như vậy, trừ khi khe khác đang dùng thiết bị
đó hay Cuebo đang giữ nó cho khe khác, còn có hai thì vẫn báo chưa kết nối. Thiết bị có
trong danh sách mà không mở được thì được thử lại mỗi giây một lần.

**Hai thiết bị giống hệt.** Cắm vào cổng khác, thiết bị có thể được hệ điều hành cấp một mã
mới, nhất là trên Windows và macOS. Nếu chỉ có một thiết bị như vậy, Cuebo dùng nó thay cho
thiết bị đã chọn, và Cài đặt ghi rõ: *Đang dùng thay cho …* dưới khe 1,
*Đã kết nối thay cho …* dưới khe 2 hay 3. Chọn thiết bị đó trong danh sách để giữ nó. Chưa
chọn lại thì lần nào nó cũng chỉ là thiết bị thay, và khi cắm thêm một thiết bị giống hệt,
khe sẽ chờ mãi thiết bị đã chọn. Thiết bị chỉ được lưu bằng tên trơn, như *USB* từ cài đặt
cũ, vẫn được tìm theo tên. Trong Cài đặt nó hiện là *USB (theo tên)*, cạnh mục của chính nó
trong danh sách (*USB (2 kênh)*), và ô chọn đang chỉ *USB (theo tên)*. Chọn mục của chính
thiết bị, không phải *USB (theo tên)*, thì Cuebo nhớ chính thiết bị; chọn lại
*USB (theo tên)* thì không đổi gì. Điều này áp dụng cho **Thiết bị ra**, **Thiết bị khe 2**
và **Thiết bị khe 3**.

### Cách khác: một thiết bị do hệ điều hành ghép

Một thiết bị có nhiều kênh là đủ để đưa nhạc ra một card và LTC ra một card khác. Hệ điều
hành ghép hai card thành một thiết bị, và Cuebo thấy nó là một thiết bị có kênh của cả hai.
Cách này phát nhạc ra cả hai card mà không cần **Phát nhạc** ở khe 2 hay 3: Cuebo thấy một
thiết bị và một đồng hồ, còn hai card giữ cùng nhịp ra sao là việc của hệ
điều hành.

*Chưa thử trên máy thật.*

**macOS: Aggregate Device**

1. Mở **Audio MIDI Setup** (Applications › Utilities).
2. Bấm **+** ở góc dưới bên trái và chọn **Create Aggregate Device**.
3. Trong danh sách, tick **Use** cho từng card. Thứ tự tick các đầu ra quyết định số kênh,
   nên tick card phát nhạc trước và card phát LTC sau.
4. Đặt **Clock Source** là card phát nhạc, và tick **Drift Correction** cho mọi card còn
   lại. Hệ điều hành sẽ bù độ trôi giữa hai đồng hồ.
5. Trong Cuebo, mở **Cài đặt > Đầu ra âm thanh** và chọn Aggregate Device ở **Thiết bị ra**.
6. Đặt các kênh của card thứ nhất là **Nhạc Track kênh trái** và **Nhạc Track kênh phải**,
   và một kênh của card thứ hai là **LTC**. Các kênh còn lại để **Tắt**.

**Linux: PipeWire**

PipeWire có thể ghép nhiều đầu ra thành một sink chung (combine-sink). Nếu máy bạn có tính
năng này, ghép hai card thành một sink, chọn nó trong Cuebo và đặt kênh như trên. Cách tạo
sink tùy bản phân phối, và Cuebo không tự làm việc đó.

**Windows**

Hệ điều hành không có thiết bị ghép nào mà Cuebo dùng được. Hãy dùng một card có đủ cổng
ra, hoặc các khe ở trên cho LTC ra card thứ hai hay thứ ba.

### Mức trên thanh dưới cùng

Ở bên phải thanh dưới cùng:

- **OUT** là âm lượng nhạc, từ -60 dB tới 0 dB. Ở -60 dB nó ghi *Tắt* và nhạc im hẳn. Nó
  không đổi LTC.
- **LTC** là mức LTC, từ -40 dB tới 0 dB; lúc đầu là -18 dB.
- Nút hình loa, **Tắt LTC**, làm LTC im và để nhạc phát tiếp.
- **Tắt OSC** dừng các thông điệp OSC của cue (xem
  [Khi nào thông điệp đi](#khi-nào-thông-điệp-đi)).

Thanh trượt đổi tiếng ngay trong lúc bạn kéo, và giá trị được lưu khi bạn thả tay. Ở bản
dựng không có lõi phát âm thanh, như khi giao diện chạy trong trình duyệt, thanh dưới cùng ghi
*Bản dựng này chưa có lõi phát âm thanh* và bốn điều khiển này bị tắt. Khi cửa sổ hẹp hơn
1200 px, số dB của **OUT** và **LTC** (và chữ *Tắt*) bị ẩn.

### Đồng hồ mức

*Chưa thử trên máy thật.*

Đồng hồ mức hiện mức đỉnh của từng kênh ra của một khe thiết bị, đúng như lúc nó ra dây: sau
định tuyến, âm lượng **OUT**, mức LTC, **Tắt** và **Mono**. Dùng nó để thấy nhạc và timecode
ra đúng kênh bạn định, và không kênh nào bị cắt.

- **Thanh dưới cùng:** một đồng hồ mảnh cho khe 1, mỗi kênh có phát gì đó một vạch, ở bên phải,
  sau các nút tắt tiếng. Đồng hồ này không ghi tên kênh và bỏ qua các kênh **Tắt**;
  để con trỏ trên đèn ở cuối vạch thì thấy số kênh.
- **Cài đặt > Đầu ra âm thanh:** một đồng hồ cho khe 1 dưới các kênh của nó, có tên thứ mỗi
  kênh phát (*Trái*, *Phải*, *Mono*, *LTC*, *Tắt*), và một đồng hồ cho **Khe 2** và **Khe 3**
  dưới các kênh của khe khi khe đang bật.

Cách đọc:

- Mỗi vạch chạy từ −60 dBFS ở bên trái tới 0 dBFS ở bên phải, có vạch chia ở −18, −6 và
  0 dBFS. Dưới −60 dBFS thì vạch trống. LTC ở mức ban đầu, −18 dBFS, chạm vạch chia đầu.
- Vạch lên ngay và tụt 20 dB mỗi giây. Một dấu mảnh đứng ở đỉnh cao nhất trong 1,5 giây, rồi
  tụt cùng tốc độ.
- Đèn tròn ở bên phải vạch chuyển đỏ khi một đỉnh chạm 0 dBFS, đỉnh thang: tiếng ở kênh đó bị
  cắt. Đèn đỏ tới khi bạn bấm vào nó. Mỗi kênh có đèn riêng.
- Trong Cài đặt, kênh **Tắt** luôn trống. Kênh **Mono** hiện nhạc như lúc ra dây, trái và phải cộng lại rồi
  chia đôi.
- Khe chưa mở được thiết bị thì đồng hồ mờ đi và ghi *Không có thiết bị*. Khi ấy khe 1 vẫn
  chạy, vì Cuebo phát im lặng theo đồng hồ riêng: có thể kiểm định tuyến trước khi cắm thiết
  bị. Khe 2 hay 3 để các kênh trống tới khi thiết bị của nó mở.
- Khe đặt cùng thiết bị với khe 1 hiện đồng hồ của khe 1.
- Đồng hồ được đọc khoảng 30 lần mỗi giây, và chỉ khi có một đồng hồ trên màn hình. Cửa sổ bị
  ẩn thì đồng hồ dừng.

Ở bản dựng không có lõi phát âm thanh, như khi giao diện chạy trong trình duyệt, đồng hồ ghi
*Không có thiết bị* và không chạy.

### Track dài

*Chưa thử trên máy thật.*

Một track có thể dài tới 4 giờ. Track tới 90 phút được giữ trong bộ nhớ khi phát, như trước.
Track dài hơn được đọc một lần vào cache trên đĩa, rồi phát từ đó, nên tốn ít bộ nhớ.

- **Lần đầu.** Trong lúc một track dài được đọc vào cache, thanh dưới cùng ghi *Đang chuẩn
  bị nhạc… 42%*, và nút **Phát** mờ đi, trỏ vào thì hiện đúng câu đó, tới khi cache xong.
  Đọc một file 4 giờ mất một lúc. Nếu bạn chọn track khác hay đóng Cuebo trước khi xong, lần
  sau việc đọc làm lại từ đầu.
- **Từ đó về sau** track phát ngay từ cache, kể cả sau khi mở lại Cuebo. Track chỉ được đọc
  lại khi file nhạc của nó đổi (một file khác ở chỗ đó, file ở chỗ khác, hay kích thước hoặc
  ngày sửa mới), khi các kênh LTC được tách khỏi nhạc thay đổi (xem
  [File có LTC ghi sẵn](#file-có-ltc-ghi-sẵn)), hay khi thiết bị âm thanh chạy ở tần số lấy mẫu
  khác.
- **Track kế.** Track kế dài được đọc vào cache ngay khi track này nạp xong, chậm hơn khi
  track này đang phát. Tới lúc chuyển, thanh transport ghi *Track kế: đang chuẩn bị nhạc…
  42%*. Nếu nó chưa xong khi track này hết, Cuebo chuyển sang nó và chờ tới khi cache xong rồi
  mới phát. Trong lúc chờ, nút hiện **Tạm dừng**: bấm Tạm dừng (hay Dừng) thì hủy việc chờ, và
  track không tự phát nữa. Một lần Phát hay Go bấm lúc track còn đang chuẩn bị cũng vậy.
- **Track kế đọc dở.** Nếu bạn nạp ngay track kế đó, hay nạp một track khác, việc đọc của nó
  vẫn chạy tiếp trong nền; mỗi lúc chỉ có một việc đọc như vậy. Nạp lại track đó, hay đặt nó
  làm track kế lại, thì tiến độ đi tiếp chứ không về 0 %. Đặt track kế là một file khác, không
  còn track kế, đổi tần số lấy mẫu hay thoát Cuebo thì việc đọc nền bị hủy. Trước show, hãy chọn lần
  lượt từng track dài và chờ tới khi xong.
- **Ở đâu.** Cache là thư mục `pcm-cache` trong thư mục dữ liệu của Cuebo
  (`%APPDATA%\io.github.nautiam.cuebo\` trên Windows,
  `~/Library/Application Support/io.github.nautiam.cuebo/` trên macOS,
  `~/.local/share/io.github.nautiam.cuebo/` trên Linux). Cache giữ mẫu ở tần số của thiết
  bị: khoảng 1,3 GB cho mỗi giờ nhạc ở 48 kHz, gấp đôi ở 96 kHz. Giới hạn 20 GB chứa được
  khoảng 15 giờ ở 48 kHz.

**Cài đặt > Đầu ra âm thanh** có nhóm **Track dài**:

- **Giới hạn cache (GB)** lúc đầu là 20, từ 1 tới 1024; giá trị ngoài khoảng đó thành đầu
  mút gần nhất. Đổi là có tác dụng ngay. Khi cache vượt giới hạn, file lâu chưa dùng nhất bị
  xóa trước; track đang nạp và track kế luôn được giữ lại. Một track lớn hơn giới hạn vẫn
  được đọc vào cache và phát được, và khi đó cache vượt giới hạn.
- **Xóa cache** xóa mọi file trong cache, trừ file của track đang nạp và track kế, và cả các
  file ghi dở mà một lần chạy Cuebo bị thoát giữa lúc đọc để lại, dù cũ hay mới. Rồi nó
  ghi đã xóa gì và giữ gì:

  | Khi | Nó ghi |
  | --- | --- |
  | Có file được xóa, giữ track đang nạp hay track kế | *Đã xóa 5,2 GB khỏi cache; giữ lại 2,6 GB cho track đang nạp và track kế.* |
  | Có file được xóa, không giữ gì | *Đã xóa 5,2 GB khỏi cache.* |
  | Chỉ có track đang nạp và track kế | *Không có gì để xóa: giữ lại 2,6 GB cho track đang nạp và track kế.* |
  | Cache trống | *Cache đã trống sẵn.* |
  | Một số file không xóa được | *Đã xóa 5,2 GB, nhưng một số file không xóa được: cache vẫn còn 3,1 GB.* |
  | Không xóa được file nào | *Không xóa được file nào: cache vẫn còn 3,1 GB.* |
  | Có file được xóa, không biết còn lại bao nhiêu | *Đã xóa 5,2 GB, nhưng một số file không xóa được.* |
  | Không xóa được gì, không đọc được thư mục | *Không xóa được cache.* kèm lý do |

  Phần giữ lại là cache của track đang nạp và của track kế: khi một track khác được nạp hay
  thành track kế, **Xóa cache** xóa cả phần đó. Khi có file không xóa được, trỏ vào dòng đó
  thì thấy số file (*3 files in the cache could not be removed*, chỉ có tiếng Anh).

Khi có chuyện:

- **Đĩa đọc không kịp.** Nếu một đoạn nhạc không được đọc từ đĩa kịp lúc, đoạn đó im, kim
  phát, timecode (LTC, MTC, Art-Net) và các cue OSC vẫn chạy tiếp không nhảy, rồi nhạc fade
  vào lại. Thanh dưới cùng ghi *Nhạc bị ngắt: không đọc kịp từ đĩa*, tới 5 giây sau lần ngắt
  cuối, cả trong Show Mode.
- **Đĩa không đọc được.** Một phần cache không đọc được nghe cũng như vậy: đoạn đó im, và
  thanh dưới cùng ghi *Nhạc bị ngắt: không đọc kịp từ đĩa*. Sau ba lần lỗi liền, thanh dưới
  cùng ghi *Không đọc được cache của track này: xóa cache rồi nạp lại track*; trỏ vào thì hiện
  *the cache could not be read:* kèm lý do (câu này chỉ có tiếng Anh). Dòng này tự hết khi đọc
  lại được cache. Nếu nó không hết, bấm **Xóa cache** rồi chọn lại track: cache được tạo lại.
- **Đĩa đầy.** Khi không ghi được cache, Cuebo xóa trước mọi cache cũ không cần tới rồi thử
  lại. Nếu vẫn không đủ chỗ, không có gì ghi dở được giữ lại, và thanh dưới cùng ghi
  *Không đủ chỗ trên đĩa cho cache của track này: dọn bớt đĩa hoặc xóa cache*; trỏ vào thì
  hiện lý do, *not enough disk space for the cache* (câu này chỉ có tiếng Anh). Hãy dọn chỗ
  trên đĩa chứa thư mục dữ liệu của Cuebo (không phải đĩa chứa file nhạc), rồi chọn lại track.
- **Cache cũ không xóa được.** Thanh dưới cùng, và Cài đặt > Đầu ra âm thanh, ghi
  *Không xóa được một số cache nhạc cũ: cache có thể vượt giới hạn*; trỏ vào thì thấy số file,
  hay lý do không đọc được thư mục (câu này chỉ có tiếng Anh). Thường là do một chương trình
  khác đang giữ file (trình diệt virus trên Windows), hay quyền của thư mục không cho. Nhạc
  vẫn phát. Đóng chương trình đó rồi bấm **Xóa cache**: dòng này hết khi không còn file nào
  kẹt.
- **Dài hơn 4 giờ.** Track như vậy bị từ chối: thanh dưới cùng ghi
  *Track này dài hơn 4 giờ: Cuebo không phát được*, trỏ vào thì hiện lý do,
  *longer than 4 hours* (câu này chỉ có tiếng Anh).
- **File không ghi độ dài.** Có file không cho biết nó dài bao nhiêu: vài file MP3, file FLAC
  không ghi số mẫu, vài file Ogg và AAC. File như vậy không vào được cache, nên chỉ phát từ bộ
  nhớ, tới 90 phút. File dài hơn bị từ chối, sau khi Cuebo đã đọc nó tới mốc đó, nên mất một
  lúc: thanh dưới cùng ghi
  *File này không ghi độ dài và dài hơn 90 phút: hãy lưu lại thành FLAC*, trỏ vào thì hiện lý
  do bằng lời của engine (chỉ có tiếng Anh). Hãy lưu lại file thành FLAC rồi trỏ track sang
  file mới.

Thanh dưới cùng nói rõ chuyện gì và nên làm gì; trỏ vào thì luôn hiện lý do gốc của engine, bằng
tiếng Anh. Chuyện nào nó không nhận ra thì vẫn ghi *Không phát được file nhạc của track này*.
Khi thiết bị âm thanh cũng có lỗi, lỗi của track hiện thành thông báo thứ hai bên cạnh thông
báo của thiết bị, và mất đi khi một lần nạp sau đọc được file. Lỗi của cache cũng hiện như
vậy, bên cạnh lỗi của thiết bị hay của file; không lỗi nào báo hai lần.

| Chuyện | Thanh dưới cùng ghi | Nên làm |
| --- | --- | --- |
| File không có tiếng: video không có track âm thanh, hay file âm thanh không chứa gì | *File của track này không có tiếng* | Trỏ track sang một file có tiếng. |
| Đĩa chứa cache đầy | *Không đủ chỗ trên đĩa cho cache của track này: dọn bớt đĩa hoặc xóa cache* | Dọn chỗ trên đĩa chứa thư mục dữ liệu của Cuebo, hoặc bấm **Xóa cache**, rồi chọn lại track. |
| Track dài hơn 4 giờ | *Track này dài hơn 4 giờ: Cuebo không phát được* | Cắt file thành các track ngắn hơn. |
| File không ghi độ dài và dài hơn 90 phút | *File này không ghi độ dài và dài hơn 90 phút: hãy lưu lại thành FLAC* | Lưu lại thành FLAC rồi trỏ track sang file mới. |
| Không đọc được cache | *Không đọc được cache của track này: xóa cache rồi nạp lại track* | Bấm **Xóa cache** rồi chọn lại track. |
| Đĩa chứa cache không nhận file lớn như vậy (thường là FAT32, mỗi file tối đa 4 GB) | *Đĩa chứa cache không giữ được file lớn như vậy (FAT32)* | Để thư mục dữ liệu của Cuebo trên một đĩa không phải FAT32 (NTFS, APFS, ext4). |
| Không ghi được cache | *Không ghi được cache của track này: kiểm tra quyền ghi vào thư mục dữ liệu của Cuebo* | Kiểm tra quyền của thư mục dữ liệu của Cuebo, rồi chọn lại track. |
| Chuyện khác | *Không phát được file nhạc của track này* | Trỏ vào để xem lý do. |

**Dời kim phát trong track dài.** Bấm hay kéo trên dạng sóng hay thước, **Tới cue**, chọn một
cue trong bảng hay một lệnh OSC tới chỗ mà nhạc chưa được đọc thì chờ nhạc, tối đa 250 ms:
nhạc, kim phát, timecode (LTC, MTC, Art-Net) và các cue OSC vẫn chạy tiếp từ chỗ cũ, rồi cùng
nhảy tới đó. Một lần dời kim phát thôi chờ ngay khi có lần dời mới hơn, nên khi kéo trên
thước, kim phát không bao giờ bị giữ lại, và nó dừng đúng chỗ bạn thả. Nếu sau 250 ms nhạc vẫn
chưa có thì vẫn nhảy: nhạc im tới khi đọc xong, và thanh dưới cùng ghi
*Nhạc bị ngắt: không đọc kịp từ đĩa*. [Vòng lặp A–B](#vòng-lặp-ab) giữ sẵn phần nhạc từ A trở
đi, nên mỗi vòng quay về A không bị hụt.

### Timecode

**Cài đặt > Timecode** có một nhóm cho mỗi đường ra.

- **LTC:** **Mức LTC** và **Tắt LTC**, giống trên thanh dưới cùng. Kênh nào mang LTC thì
  chọn ở [Đầu ra âm thanh](#đầu-ra-âm-thanh).
- **MTC:**
  - **Gửi MIDI Timecode** để bật.
  - **Cổng MIDI:** trên macOS và Linux lựa chọn đầu tiên là **Cuebo (cổng ảo)**: Cuebo tạo
    một cổng MIDI tên `Cuebo` để các phần mềm khác trên cùng máy nghe. Windows không có cổng
    MIDI ảo: hãy cài loopMIDI, tạo một cổng trong đó, rồi chọn cổng đó ở đây. Với một
    MIDI interface hay cổng MIDI vào của bàn điều khiển, chọn thẳng cổng của nó. **Làm mới**
    đọc lại danh sách cổng, và mở lại cổng đã chọn nếu trước đó mở hỏng: bật loopMIDI sau
    Cuebo thì bấm **Làm mới**. Khi không phát gì, nút này luôn mở lại cổng, nên cổng bị xóa
    rồi tạo lại thì cũng bấm nút này. Mở **Cài đặt > Timecode** cũng có tác dụng như **Làm
    mới**. Cổng đã lưu mà không còn trong danh sách vẫn nằm đó, ghi *tên (chưa kết nối)*.
- **Art-Net:**
  - **Gửi Art-Net timecode** để bật.
  - **Giao diện mạng:** **Tự chọn**, hoặc giao diện để gửi đi, ghi dạng *tên (địa chỉ)*. Ô
    này có nút **Làm mới** riêng để đọc lại danh sách, và giao diện đã lưu mà không còn trong
    danh sách vẫn nằm đó, ghi *tên (chưa kết nối)*.
  - **Broadcast** gửi cho mọi máy trong mạng; **Một địa chỉ** gửi cho một máy, có địa chỉ
    IPv4 ghi vào ô **Địa chỉ IP** (ví dụ `192.168.1.50`). Địa chỉ không phải IPv4 thì ô
    báo lỗi và không được lưu.
  - Art-Net dùng cổng UDP 6454.
- **Offset (khung)**, trong nhóm MTC và Art-Net, dời timecode mà đường ra đó gửi đi từ -30
  tới 30 khung, cho thiết bị nhận chạy sớm hay muộn. Giá trị ngoài khoảng đó thành đầu mút
  gần nhất khi bạn rời ô.
- Mỗi nhóm có dòng trạng thái: *Đang tắt*, *Đang gửi* hoặc *Không gửi được*, kèm lý do sau
  *Không gửi được* (cổng không còn, giao diện mạng không có). Khi MTC không gửi được, thanh
  dưới cùng cũng ghi *Lỗi gửi MTC: xem Cài đặt > Timecode*, và với Art-Net cũng vậy. Cả hai
  cùng không gửi được thì gộp một dòng: *Lỗi gửi MTC, Art-Net: xem Cài đặt > Timecode*.
  Đầu ra gửi lại được thì hiện *Đang gửi* sau khi đã 5 giây không lỗi.
- **Đặt lại mặc định** trả mọi cài đặt timecode về như cũ: LTC ở -18 dB và không tắt, MTC và
  Art-Net tắt, cổng ảo, tự chọn giao diện mạng, broadcast, không offset, và với
  **Timecode vào**: **Nguồn** Tắt, **Follow (chỉ theo dõi)**, không offset và chạy đà 10 khung.

### Các đường ra làm gì

- **Timecode là offset của track cộng với vị trí kim phát**, theo frame rate của track,
  làm tròn xuống khung. Đó cũng là timecode trên đồng hồ.
- **Trong pre-roll**, timecode đếm dần lên tới offset trong khi nhạc im.
- **Tạm dừng:** LTC im; MTC và Art-Net gửi vị trí thêm một lần rồi ngừng.
- **Dời kim phát:** LTC bắt đầu lại ở biên khung kế tiếp; MTC gửi một gói full-frame mang vị
  trí mới.
- **Rút thiết bị âm thanh của khe 1 khi đang phát:** timecode chạy tiếp cùng kim phát, theo
  đồng hồ của máy tính, và thanh dưới cùng ghi *Thiết bị âm thanh đã ngắt: nhạc đang im lặng,
  timecode vẫn chạy*, hoặc *Thiết bị âm thanh đã ngắt: nhạc và LTC trên đó đang im lặng, kim
  phát và timecode khác vẫn chạy* khi khe 1 có kênh đặt là **LTC**. Cắm lại thì Cuebo tự mở
  nó; nhạc vào lại đúng chỗ kim phát đang tới (xem
  [Khi thiết bị âm thanh mất](#khi-thiết-bị-âm-thanh-mất)).
- **Không mở được thiết bị âm thanh:** thanh dưới cùng ghi *Không mở được thiết bị âm thanh:
  đang phát im lặng*, khe 1 ghi *Không mở được thiết bị · Cuebo thử lại mỗi giây*, và kim
  phát cùng timecode chạy trong im lặng. Khi thiết bị còn trong danh sách, Cuebo thử mở nó
  mỗi giây một lần, và mở được là mở ngay; khi đó dòng báo tắt. Thiết bị không còn trong
  danh sách thì là *Chưa kết nối*, và được mở khi nó trở lại.
- **Không phát được nhạc của một track:** thanh dưới cùng ghi
  *Không phát được file nhạc của track này*.
- **Khi đang phát, máy không tự ngủ.**

### Giới hạn

- Track có thể dài tới 4 giờ; track dài hơn 90 phút phát từ cache trên đĩa (xem
  [Track dài](#track-dài)).
- Nhạc được phát ở khe 1; khe 2 và 3 mang LTC, và một bản nhạc của khe 1 khi **Phát nhạc**
  bật (xem *Ba khe thiết bị*). Chưa có ASIO trên Windows.
- Mở Cuebo lần thứ hai thì không có bản thứ hai chạy: cửa sổ đang mở được đưa lên trước.
  Trên Linux với GNOME, cửa sổ đã thu nhỏ vẫn nằm thu nhỏ; bấm Cuebo trên dock.

## Chạy theo timecode từ máy khác

*Chưa thử với thiết bị thật* (đầu vào LTC, cổng MIDI, bàn gửi Art-Net); các bước còn phải
thử nằm trong [danh sách thử phần cứng](../hardware-checklist.md#timecode-in).

Cuebo nghe được timecode từ máy khác (bàn âm thanh, máy phát nhạc, bàn ánh sáng) và hoặc
hiện máy đó đang ở đâu, hoặc phát nhạc theo máy đó. Mỗi lần Cuebo nghe một nguồn.

### Chọn nguồn

**Cài đặt > Timecode** có hai nửa: **Timecode vào** ở trên và **Timecode ra** bên dưới (LTC,
MTC và Art-Net như trước). Nhóm **Timecode vào** có ô **Nguồn**:

- **Tắt** (mặc định).
- **LTC từ đầu vào âm thanh:** chọn **Thiết bị vào** và **Kênh** mang LTC. Thiết bị vào không
  cần là thiết bị ra.
- **MIDI Timecode:** chọn **Cổng MIDI** để nghe. Trên macOS và Linux, danh sách bắt đầu bằng
  **Cuebo In (cổng ảo)**: Cuebo tạo một cổng MIDI tên `Cuebo In` để chương trình khác trên
  cùng máy gửi vào. Windows không có cổng MIDI ảo: dùng loopMIDI, như với MTC ra. Bật
  loopMIDI sau Cuebo thì cổng mở khi bấm **Làm mới** và cổng hiện trong danh sách.
- **Art-Net timecode:** chọn **Giao diện mạng** và, nếu muốn, một **Stream** (0 đến 255).
  Để trống **Stream** thì Cuebo nhận mọi stream.

Cổng ảo `Cuebo In` có trên macOS và Linux, như cổng ra ảo.

Cài đặt còn có **Offset (khung)**, dịch timecode vào từ -30 đến 30 khung cho nguồn đến sớm
hay muộn (ví dụ giao diện âm thanh chậm). Nhóm này hiện trạng thái: *Tắt*, *Không có tín
hiệu*, *Đang khóa*, *Đã khóa*, *Đang chạy đà* hoặc *Đã dừng*, kèm lý do khi có vấn đề (không mở được
thiết bị hay cổng, cổng đang bận, khác frame rate).

Cuebo không gửi ra và nghe vào cùng một cổng MIDI: Cài đặt từ chối lựa chọn đó. Art-Net do
chính Cuebo gửi mà quay lại thì bị bỏ qua.

Art-Net dùng cổng UDP 6454 và Cuebo không dùng chung cổng. Nếu chương trình khác trên
cùng máy đã giữ cổng (ví dụ phần mềm onPC của một bàn), nhóm này báo *Cổng 6454 đang bận*.
Hãy đóng chương trình kia, hoặc nghe từ máy khác. Muốn thử mở lại cổng, hãy đổi một cài
đặt bất kỳ của nhóm, ví dụ **Nguồn** sang **Tắt** rồi chọn lại.

### Follow và Chase

Ô **Chế độ** có hai lựa chọn.

- **Follow (chỉ theo dõi):** transport của Cuebo không đổi. Thước thời gian vẽ thêm một **kim
  thứ hai** ở vị trí timecode vào, và đồng hồ hiện thêm dòng **IN** với timecode vào. Không
  có gì phát hay gửi ra vì timecode vào. Dùng để xem máy kia đang ở đâu và cue kế là cue nào.
- **Chase (chạy theo):** Cuebo tự phát, nhảy và tạm dừng cho khớp timecode vào, và nhạc ra
  loa. Timecode vào trừ offset của track là vị trí trong track. Trước đầu track, Cuebo đứng
  chờ ở đầu, im lặng; sau cuối track thì đứng chờ ở cuối. Lần phát đầu trên một thiết bị âm
  thanh vừa mở có thể chậm tới 200 ms, trong lúc Cuebo đợi thiết bị cho biết độ trễ của nó;
  vị trí vẫn theo timecode vào.

Lúc đầu là **Follow**. Chọn nguồn không bao giờ tự phát nhạc; bạn tự chuyển sang
**Chase**.

Cuebo không đổi tốc độ nhạc cho khớp máy kia. Hai đồng hồ lệch nhau vài mili giây mỗi
phút, nên khi Cuebo lệch vị trí vào hơn 2 khung trong nửa giây thì nó nhảy lại cho khớp. Lúc
đó có thể nghe một tiếng click nhỏ. Khi timecode vào nhảy quá một khung và ở yên chỗ mới,
Cuebo nhảy theo ngay.

Với một [track dài](#track-dài) phát từ cache, Cuebo không chờ nhạc khi timecode vào đang điều
khiển, để không bao giờ chậm hơn máy kia. Sau một cú nhảy lớn, nhạc có thể im một lúc, lâu
bao nhiêu tùy đĩa, và thanh dưới cùng ghi *Nhạc bị ngắt: không đọc kịp từ đĩa*.

Cuebo chỉ chạy theo trên track đang chọn và không tự đổi track. Khi timecode vào thuộc
track khác, nhóm này ghi *Timecode vào thuộc track …* và Cuebo đứng chờ. Khi bạn tự chọn
track khác, Chase vẫn bật, dù **Về đầu track khi đổi track** bật hay tắt: timecode vào quyết
định vị trí trong track mới.

Đổi kênh LTC, file nhạc, hay file của Media 2 hoặc Media 3 của track đang chạy theo thì Chase vẫn
bật, nhưng nhạc dừng một chút rồi phát tiếp đúng chỗ của timecode vào. Cue rơi đúng lúc đó có thể
không được gửi, nên hãy sửa trước buổi diễn.

Khi đang Chase, nút **Phát** và phím Space đổi thành **Thôi chạy theo**. Bấm vào thì
Cuebo về **Follow**, và **Chế độ** trong Cài đặt cũng chuyển sang **Follow**. Tạm dừng và mọi
lần dời kim phát cũng vậy: bấm vào dòng thời gian, các phím dời kim phát, về đầu hay về cuối,
nhảy tới một cue, hoặc các lệnh OSC `/cuebo/transport/goto`, `/cuebo/cue/goto` và
`/cuebo/transport/stop`; lần dời đó chỉ làm thôi chạy theo, không dời kim phát. Nếu bạn vẫn
kéo tiếp thì khi đã thôi chạy theo, kim phát đi theo chuột. Thôi chạy theo không
đổi trạng thái phát: nếu nhạc đang phát thì nó phát tiếp, theo đồng hồ của chính Cuebo.
Lần bấm Phát hay Tạm dừng kế tiếp dùng như thường, nên bấm thêm một lần để dừng nhạc. Muốn
chạy theo lại thì chọn **Chase**. Thanh dưới cùng ghi
**Đang chạy theo** trong lúc chạy theo. Chase tắt [vòng lặp A–B](#vòng-lặp-ab), và sau đó
vòng lặp vẫn tắt.

Nếu thiết bị của khe 1 mất trong lúc chạy theo, chạy theo vẫn tiếp tục như khi đang phát (xem
[Khi thiết bị âm thanh mất](#khi-thiết-bị-âm-thanh-mất)): kim phát, timecode ra, các cue và
OSC chạy tiếp, chỉ nhạc im. Khi thiết bị trở lại, nhạc vào tại kim phát với fade-in 5 ms.

Timecode Cuebo gửi ra (LTC, MTC, Art-Net) vẫn được tạo từ vị trí của chính Cuebo, nên bàn ở
phía sau thấy đồng hồ đều ngay cả khi nguồn rung. Nhờ vậy Cuebo làm cầu nối: LTC vào từ bàn
âm thanh, Art-Net ra cho bàn ánh sáng không có đầu vào LTC. Ở **Follow**, các đường ra vẫn
theo transport của riêng Cuebo như trước.

### Kim thứ hai

Ở cả **Follow** và **Chase**, thước thời gian vẽ kim thứ hai, màu khác, tại vị trí timecode
vào khi nó nằm trong track đang chọn. Timecode của kim là dòng **IN** trên đồng hồ: timecode
nguồn gửi, bớt offset của track. Kim chỉ di chuyển khi có tín hiệu.

### Khi mất tín hiệu

- **Chạy đà:** khi tín hiệu ngừng không báo trước (dây LTC rớt vài khung, mạng giật), Cuebo
  chạy tiếp ở tốc độ cuối trong một lúc ngắn rồi dừng ở chỗ đã tới. Nhóm này ghi *Đang chạy
  đà*, rồi *Không có tín hiệu*.
- Nguồn dừng có chủ ý (thông điệp full-frame của MIDI Timecode, hay timecode đứng yên 2
  khung) thì Cuebo dừng ngay, không chạy đà.
- Cuebo không bao giờ tự chuyển sang nguồn hay thiết bị khác. Dòng dưới **Thiết bị vào** ghi
  thiết bị đang dùng, *Đang dùng: tên* (với **Mặc định của hệ điều hành** là tên của đầu vào
  mặc định), hoặc ghi *Không mở được tên*. Khi **Thiết bị vào** của LTC bị rút, dòng đó ghi
  *Không mở được tên*, và Cuebo tìm tên thiết bị mỗi giây một lần. Cắm lại thì nó được tự
  mở, đúng **Kênh** cũ, trong khoảng một giây, và Cuebo nghe tiếp. Nếu lúc trở lại hệ điều
  hành ghi nó dưới một nhãn khác (*USB Audio #2* thành *USB Audio* khi thiết bị cùng loại kia
  chưa cắm), Cuebo mở nó theo nhãn đó và giữ nhãn đó, và danh sách hiện nó như thường, không
  ghi *(chưa kết nối)*. Thiết bị có trong danh sách mà không mở
  được thì được thử lại mỗi giây. Với MTC và Art-Net, nhóm vẫn ghi *Không mở được đầu vào
  timecode* khi không mở được cổng.
- Cuebo chỉ tìm thiết bị vào khi nó mất trong lúc đang chạy. Có hai trường hợp Cuebo không
  tìm: thiết bị đã thiếu từ lúc mở Cuebo, hay từ lần đổi cài đặt Timecode gần nhất; hoặc
  **Thiết bị vào** là **Mặc định của hệ điều hành**, không có tên để tìm. Khi đó hãy cắm thiết
  bị vào rồi đặt **Nguồn** về **Tắt** rồi lại **LTC từ đầu vào âm thanh** (hoặc chọn lại thiết
  bị ở **Thiết bị vào**): Cuebo sẽ mở nó.

Chạy đà kéo dài **10 khung**. Ô **Chạy đà (khung)** trong cùng nhóm chỉnh từ 0 đến 250
khung.

### Frame rate khác

Đặt track đúng frame rate của máy gửi. Nếu khác, Cuebo vẫn chạy theo nhưng nhóm này ghi
*Frame rate vào (25) khác track (30)* và các con số sẽ không khớp. Cuebo không tự đổi frame
rate của track. LTC và MIDI Timecode báo rate của chúng; Cuebo cần khoảng một giây LTC để
phân biệt 29.97 với 30.

### Show Mode và Timecode vào

Show Mode khóa ô **Nguồn** và ô **Chế độ**, vì đổi chúng giữa show là nguy hiểm. **Thôi chạy
theo** vẫn dùng được. Thoát ứng dụng khi đang chạy theo thì hỏi *Thoát khi đang phát?*, như
khi đang phát nhạc. Mất tín hiệu thì Cuebo chạy đà rồi dừng, và không đi tìm nguồn khác.

## OSC: thông điệp từ cue và lệnh từ máy khác

OSC là một thông điệp ngắn gửi qua mạng tới một chương trình hay một bàn: QLab, bàn ánh
sáng, máy chiếu. Một cue có thể gửi một thông điệp khi nhạc tới đó. Máy khác cũng có thể gửi
lệnh cho Cuebo, như Phát hay Tới cue 12.

### Thông điệp trong cue

Tích **OSC** và **COMMAND** trong **Cài đặt > Cue** để có hai cột. Lúc đầu chúng tắt. Bấm
đúp vào ô, hoặc nhấn Enter, để sửa như sửa GHI CHÚ.

Một thông điệp viết trên một dòng:

```
[QLab] /cue/12/go
/light 1 0.5 "hai chữ"
/fx/strobe true
```

- **`[tên]`** là tên một đích trong Cài đặt > OSC. Không có thì thông điệp tới đích đầu
  tiên.
- **Địa chỉ** đi sau. Nó bắt đầu bằng `/` và không có khoảng trắng.
- **Các tham số** theo sau, cách nhau bằng khoảng trắng:
  - `12` và `-3` là số nguyên;
  - `1.5` là số có phần thập phân. Dùng dấu chấm, không dùng dấu phẩy;
  - `"hai chữ"` là chữ. Trong dấu nháy, `\"` là dấu nháy và `\\` là gạch chéo ngược;
  - một từ không có dấu nháy, như `hello`, cũng là chữ;
  - `true` và `false`, viết thường, là có và không.
- Một từ bắt đầu như số thì phải là số. `1,5`, `12abc`, `1.2.3`, `+5`, `.5`, `5.` và `1e3`
  bị từ chối, không được gửi đi như chữ. Số nguyên phải vừa 32 bit.
- Tối đa 16 tham số, 256 byte cho địa chỉ và cho mỗi đoạn chữ, 512 ký tự cho cả ô, và 1024
  byte cho cả thông điệp.

Ô không đọc được có viền đỏ. Chú thích của nó nói ở đâu và vì sao: *Ký tự 4: trông như số
nhưng không phải số (dùng dấu chấm: 1.5)*. Khi đang gõ, dòng đó cũng hiện dưới ô. Thông điệp
không đọc được vẫn được giữ để bạn sửa, và không được gửi. Chữ dài quá 512 ký tự bị từ chối,
không bị cắt.

### Tên trong ngoặc nhọn

Tên trong ngoặc nhọn được thay bằng một giá trị của cue trước khi thông điệp được đọc. Chữ
hoa hay thường không quan trọng.

| Tên | Được thay bằng |
|---|---|
| `{CueID}` | Số cue; trống nếu không có. |
| `{CueType}` | Tên loại cue. |
| `{CueLabel}` | Nhãn. |
| `{Command}` | COMMAND của cue. |
| `{Note}` | Ghi chú. |
| `{PositionSeconds}` | Thời điểm của cue tính bằng giây từ đầu nhạc, dạng số. Offset của track không tính. |
| `{PositionHHMMSSFF}` | Thời điểm bảng cue hiện, có cộng offset của track, dạng chữ. |
| `{Fade}` | Thời gian fade lên của cue, bằng giây, dạng số. |
| `{OutFade}` | Thời gian fade xuống, bằng giây, dạng số. |

- **Chữ** (`CueID`, `CueType`, `CueLabel`, `Command`, `Note`, `PositionHHMMSSFF`) đứng giữa
  các tham số thành đúng một tham số chữ, dù nó chứa gì: dấu nháy, khoảng trắng hay gạch chéo
  ngược cũng không phá được thông điệp. `/text {CueLabel}` với nhãn `Say "hi"` gửi
  `/text "Say \"hi\""`. Trong dấu nháy do bạn tự viết, chữ chỉ được thoát ký tự:
  `/text "Cue {CueID}: {CueLabel}"` gửi một đoạn chữ.
- **Trong địa chỉ**, chữ được đặt vào nguyên vẹn, chỉ có khoảng trắng và dấu nháy đổi thành
  `_`: `/cue/{CueID}/start` với cue 12 gửi `/cue/12/start`, và nhãn `Intro A` trong
  `/go/{CueLabel}` gửi `/go/Intro_A`.
- **Số** được viết với tối đa 3 chữ số thập phân và ít nhất một: 12 là `12.0`, 12.3456 là
  `12.346`. Fade không có là `0.0`. Số không bao giờ bị đặt trong dấu nháy.
- Tên Cuebo không biết, hay tên thiếu ngoặc đóng, được để nguyên. Không có gì được thay trong
  `[tên]`, và một giá trị trông như tên không bị đọc lại.

**COMMAND** là chữ tự do cho bàn nhận. Cuebo không chạy nó. Nó đi vào file CSV khi bạn xuất
cue, và bạn gửi nó đi bằng `{Command}`.

### Thông điệp của loại cue

Trong **⋯ › Sửa loại cue…**, mỗi loại có dòng **OSC mặc định**. Cue của loại đó mà ô OSC
riêng đang trống thì gửi thông điệp của loại. Ô hiện nó mờ. Thông điệp của loại mà không đọc
được cũng đỏ ở đó.

### Khi nào thông điệp đi

- Thông điệp đi vào lúc nhạc của cue được nghe thấy, như LTC của lúc đó. Cue của loại nối
  tiếp đi ở chỗ khung của nó nằm.
- Các cue cùng một khung đi theo thứ tự trong bảng. Mỗi thông điệp là một gói riêng, gửi
  bằng UDP.
- **Khi dời kim phát:**
  - Cue mà kim nhảy qua thì không gửi.
  - Sau khi nhảy lùi từ nửa giây trở lên, phát sẽ gửi lại các cue sau chỗ mới.
  - Nhảy lùi chưa tới nửa giây, như lần bắt kịp nhỏ của chế độ Chase, không gửi lại gì.
  - [Vòng lặp A–B](#vòng-lặp-ab) gửi lại các cue của nó ở mỗi vòng, dù vòng ngắn đến đâu.
  - Tạm dừng rồi phát tiếp đúng chỗ của một cue thì không gửi cue đó hai lần.
- Cue không được gửi khi loại của nó bị ẩn trên track của nó.
- Cue không có thông điệp, hay có thông điệp không đọc được, không gửi gì.
- Khi **Tắt OSC** đang bật, không gì được gửi nhưng các cue vẫn trôi qua: tắt nó giữa bài
  không gửi bù những cue đã lỡ.
- Khi một thông điệp không gửi được, các thông điệp khác vẫn đi. Đích đếm số thông điệp chưa
  gửi được.
- Đích gửi muộn vẫn nhận cue nghe thấy ngay trước khi bạn tạm dừng, dừng, dời kim phát hay
  nạp track khác, sau lúc đó. Đích gửi sớm có thể đã nhận các cue nằm ngay sau chỗ đó.
- Đổi offset hay địa chỉ của một đích giữa bài không gửi lại gì; cue còn đang chờ offset thì đi
  tới địa chỉ mới. Bật Gửi OSC, hay thêm hoặc bớt một đích, giữa bài thì chỉ gửi các cue còn ở
  phía trước.

### Cài đặt > OSC

**OSC ra**

- **Gửi OSC** lúc đầu tắt. Dự án do người khác làm không gửi được gì cho tới khi bạn bật nó ở
  đây: các đích thuộc về máy của bạn, không bao giờ nằm trong file dự án.
- **Gửi trạng thái** lúc đầu tắt. Khi **Gửi OSC** đang bật, nó gửi tới mọi đích, mỗi khi thay
  đổi, `/cuebo/abloop/state` (vòng lặp A–B của track đang nạp), `/cuebo/volume/state` (OUT,
  0–255), `/cuebo/transport/state` (1 khi đang phát) và `/cuebo/chase/state` (1 khi đang chạy
  theo timecode vào). Xem [Thông điệp trạng thái](#thông-điệp-trạng-thái).
- Tối đa năm đích, thêm bằng **Thêm đích**, mỗi đích có:
  - **Tên**: không trống, không trùng tên đích khác, và không có `[` hay `]`;
  - **Địa chỉ IP**: địa chỉ IPv4, như `192.168.1.50`;
  - **Cổng**: từ 1 đến 65535;
  - **Giao diện mạng**: **Tự chọn**, hoặc giao diện để gửi ra;
  - **Offset (ms)**, từ -250 đến 250: giá trị dương gửi muộn hơn, giá trị âm gửi sớm hơn, cho
    máy nhận chậm hay nhanh. Giá trị ngoài khoảng bị giữ ở đầu gần nhất.
- Mỗi đích hiện *Tắt*, *Đang gửi* hay *Lỗi*, cùng số thông điệp đã gửi và số không gửi được.
- Đích không được là địa chỉ và cổng mà Cuebo đang nghe: nó sẽ nghe lại chính thông điệp của
  mình. Cài đặt từ chối và nói rõ.

**OSC vào**

- **Nghe lệnh** lúc đầu tắt.
- **Nghe trên**: lúc đầu là **Chỉ máy này**, hoặc một giao diện mạng. Chọn giao diện mạng để
  máy khác gửi tới được.
- **Cổng nghe**: lúc đầu 8000. Nếu chương trình khác đang giữ, nhóm này báo *Cổng 8000 đang
  bận*. Nếu giao diện chọn ở **Nghe trên** không còn, nhóm báo *Không có giao diện mạng này*.
- **Máy được phép gửi**: các địa chỉ IPv4, cách nhau bằng dấu phẩy. Để trống là mọi máy tới
  được giao diện đã chọn ở trên. Danh sách không có mục nào là địa chỉ, ví dụ một tên máy gõ tay
  vào settings.json, không phải danh sách trống: Cuebo không nghe, và nhóm này báo *Không mục
  nào trong Máy được phép gửi là địa chỉ IPv4, nên OSC vào vẫn đóng*. Nếu chỉ vài mục không
  phải địa chỉ thì các máy còn lại vẫn được nghe, và dòng dưới danh sách nhắc rằng mỗi máy
  gửi phải là địa chỉ IPv4.
- Nhóm này hiện *Tắt*, *Đang nghe* hay *Lỗi*, số lệnh đã nhận và đã bỏ, và lệnh cuối.

**Tắt OSC** ở thanh dưới cùng, cạnh Tắt LTC, dừng thông điệp của các cue ngay. Nó dùng được
trong Show Mode. **Đặt lại mặc định** đưa mục này về trống.

**An toàn**

- **Máy được phép gửi** chỉ so địa chỉ IP. Một máy trong cùng mạng có thể giả địa chỉ nguồn
  của gói UDP, nên đây không phải mật khẩu hay cách xác thực nào.
- Lúc đầu Cuebo chỉ nghe trên máy này. Khi nghe trên một giao diện mạng, chỉ dùng ở mạng của
  show mà bạn tin.
- Các lệnh điều khiển việc phát, chọn cue, track, đặt âm lượng **OUT**, bật hay tắt Notes
  Overlay, và lưu dự án vào chính file của nó; chúng không bao giờ sửa dự án.
- Dự án của người khác có thể chứa thông điệp OSC. Khi **Gửi OSC** đang bật, các thông điệp đó
  đi tới các đích đặt trên máy này ngay khi bạn bấm phát. Cuebo báo điều này khi mở dự án (xem
  dưới); nếu dự án không phải của bạn, hãy xem cột OSC trước.

### Lệnh từ máy khác

Cuebo nhận các thông điệp OSC sau. Không cái nào làm đổi dự án, nên chúng dùng được cả trong
Show Mode, trừ hai lệnh của vòng lặp A–B, mà Show Mode và lúc chạy theo bỏ qua. Khi chưa mở
dự án nào, ở màn khởi động, thì chúng không làm gì, kể cả âm lượng, nhãn và lưu; chỉ hai lệnh
`/cuebo/system/` là lúc nào cũng được trả lời. Như các lệnh khác, chúng không chờ hộp thoại
đang mở.

| Địa chỉ | Tham số | Việc |
|---|---|---|
| `/cuebo/transport/play` | không | Phát |
| `/cuebo/transport/pause` | không | Tạm dừng |
| `/cuebo/transport/stop` | không | Tạm dừng và về đầu track |
| `/cuebo/transport/playpause` | không | Phát hoặc tạm dừng |
| `/cuebo/transport/goto` | giây, một số | Tới thời điểm đó của track |
| `/cuebo/cue/next`, `/cuebo/cue/prev` | không | Cue kế hoặc cue trước |
| `/cuebo/cue/goto` | số cue hoặc nhãn | Tới cue đó của track đang chọn |
| `/cuebo/track/select` | số từ 1, hoặc tên | Chọn track đó |
| `/cuebo/track/next`, `/cuebo/track/prev` | không | Track kế hoặc track trước |
| `/cuebo/chase/stop` | không | Thôi chạy theo |
| `/cuebo/abloop` | không, hoặc `0` / `1` (cả `false` / `true`) | Không tham số thì bật hay tắt [vòng lặp A–B](#vòng-lặp-ab) của track đã nạp; `0` là tắt, `1` là bật |
| `/cuebo/abloop/set` | hai số: A và B, tính bằng giây từ đầu nhạc, không âm | Đặt A và B cho vòng lặp của track đã nạp rồi bật nó; B trước A thì đổi chỗ; cả hai bằng hoặc sau cuối track thì bị bỏ qua |
| `/cuebo/volume/set` | một số từ 0 đến 255, nguyên hay không; ngoài khoảng thì lấy đầu gần nhất | Đặt âm lượng **OUT** (bảng dưới) |
| `/cuebo/volume/adjust` | một số có dấu, nguyên hay không, như `10` hay `-2.5`; giữ trong −255 đến 255 | Cộng vào âm lượng trên cùng thang 0–255, giữ trong 0 đến 255 |
| `/cuebo/label/show`, `/cuebo/label/hide` | không | Bật hay tắt [Notes Overlay](#notes-overlay), như **Công cụ > Bật Notes Overlay** |
| `/cuebo/project/save` | không | Lưu dự án vào file của nó. Không lưu gì khi dự án chưa có file, như bản sao lưu vừa mở (một dòng báo *Không lưu qua OSC: dự án chưa có file*), hay khi đang lưu dở (*Không lưu qua OSC: đang lưu dở*) |
| `/cuebo/system/ping` | không; có thì bị bỏ qua | Trả lời `/cuebo/system/pong`, không tham số |
| `/cuebo/system/version` | không | Trả lời `/cuebo/system/version` kèm phiên bản Cuebo dạng chữ, như `"0.1.0"`. Một `version` có kèm tham số là câu trả lời, không phải câu hỏi: nó bị bỏ và được đếm, để hai Cuebo không trả lời nhau mãi |

- Cue được tìm theo số trước (5.0 là cue 5), rồi theo nhãn. Cue của loại bị ẩn trên track đang
  chọn không được tìm thấy. Không có thì một dòng báo cho bạn.
- Mọi thứ khác bị bỏ và được đếm. Không lệnh nào bật hay tắt Show Mode hay sửa dự án, và chỉ
  âm lượng với Notes Overlay là đổi cài đặt.
- Hai câu trả lời đi về đúng địa chỉ và cổng mà câu hỏi gửi từ đó, đi thẳng từ cổng Cuebo
  đang nghe, dù **Gửi OSC** và **Tắt OSC** đang thế nào. Chỉ câu hỏi đã qua mọi bộ lọc mới
  được trả lời: **Máy được phép gửi**, giới hạn dưới đây, và không phải do chính Cuebo gửi.
  Một bundle chỉ được một câu trả lời, cho câu hỏi đầu; các câu hỏi sau bị bỏ và được đếm.
  Câu hỏi từ một địa chỉ multicast hay broadcast không được trả lời. Ngoài hai câu đó, không
  có gì được gửi trả lại máy gửi lệnh.
- *Lệnh cuối* trong Cài đặt > OSC hiện `ping` hay `version` cho một câu hỏi được trả lời. Câu
  hỏi không được trả lời, như câu từ một địa chỉ multicast hay broadcast, hay câu sau câu đầu
  của một bundle, không hiện ở đó và được đếm là tin bị bỏ.
- Mỗi địa chỉ được nhận tối đa 50 lệnh mỗi giây.

Thang âm lượng đều theo dB: `dB = −60 + 60 × v / 255`, với 0 là tắt, như **OUT** ở mức thấp
nhất, và 255 là 0 dB. Vài giá trị:

| Giá trị | OUT |
|---|---|
| 255 | 0 dB |
| 191 | −15.1 dB |
| 128 | −29.9 dB |
| 64 | −44.9 dB |
| 0 | *Tắt* |

- Tiếng đổi ngay. Cài đặt được ghi xuống đĩa nửa giây sau thông điệp âm lượng cuối, nên một
  lần fade bằng OSC không ghi file ở mỗi bước.
- Âm lượng do OSC đặt giữ phần lẻ, và thanh dưới cùng hiện nó với một chữ số thập phân, như
  `-29.9 dB`, dấu chấm như trong bản tiếng Anh; số nguyên thì hiện như cũ, như `-6 dB`. Ở
  một mức như −29,88 dB, núm của thanh trượt đứng ở bước gần nhất (−30) trong khi nhãn ghi
  `-29.9 dB`; kéo thanh trượt thì lại đi từng bước 1 dB.
- **Đặt lại mặc định** trong Cài đặt > Đầu ra âm thanh bỏ mức do OSC đặt mà chưa ghi vào
  file, và đưa **OUT** về 0 dB.

### Thông điệp trạng thái

Khi đánh dấu **Gửi trạng thái** trong Cài đặt > OSC, trong lúc **Gửi OSC** đang bật và **Tắt
OSC** không bật, Cuebo báo cho mọi đích biết nó đang làm gì, để một bàn điều khiển hiện được.
Các thông điệp đi ra từ cùng cổng với thông điệp của các cue.

| Địa chỉ | Tham số |
|---|---|
| `/cuebo/transport/state` | `1` khi đang phát, kể cả khi lúc chạy theo làm nó phát; `0` khi không |
| `/cuebo/volume/state` | âm lượng **OUT** trên thang 0–255 ở trên, một số nguyên: `round((dB + 60) × 255 / 60)`, nên giá trị nguyên do OSC đặt đi ra đúng như lúc vào; giá trị có phần lẻ thì đi ra đã làm tròn (`12.5` ra `13`) |
| `/cuebo/chase/state` | `1` khi đang chạy theo timecode từ máy khác, `0` khi không |
| `/cuebo/abloop/state` | trạng thái của vòng lặp A–B (dưới đây) |

- Mỗi thông điệp đi khi nó đổi, do thanh trượt, OSC hay Cài đặt, mỗi địa chỉ tối đa một lần
  trong mỗi một phần mười giây; giá trị cuối luôn được gửi.
- Cả bộ, tức trạng thái vòng lặp và ba thông điệp trên, đi một lần khi đánh dấu **Gửi trạng
  thái**, khi bật **Gửi OSC**, khi thêm một đích hay đổi địa chỉ, cổng hay giao diện của nó,
  khi tắt **Tắt OSC**, và khi thử lại một đích bị lỗi (lưu lại đúng các cài đặt đó). Chỉ đổi
  **Offset (ms)** của một đích thì không gửi gì. Không có gì gửi lặp theo giờ.
- Thông điệp bị vỏ từ chối thì không được thử lại cho tới lần thay đổi kế tiếp, như trạng
  thái vòng lặp.
- Cuebo không gửi trạng thái ghi âm hay kết nối, và không gửi vị trí phát.

### Trạng thái của vòng lặp A–B

Các thông điệp trạng thái có cả [vòng lặp A–B](#vòng-lặp-ab) của track đã nạp đang thế nào.

| Địa chỉ | Tham số |
|---|---|
| `/cuebo/abloop/state` | Ba: bật (`1`) hay tắt (`0`), một số nguyên; rồi A và B, tính bằng giây từ đầu nhạc, là số có phần thập phân |

- A và B là những điểm dải vòng lặp đang hiện: A chưa đặt là đầu track, B chưa đặt là cuối
  track, và A không bao giờ sau B. Chúng vẫn được gửi khi vòng lặp tắt.
- Bật là `1` chỉ khi vòng lặp đang chạy. Lúc chạy theo timecode vòng lặp tắt, nên gửi `0`.
- Khi chưa mở dự án hay chưa nạp track nào, thông điệp là `0 0.0 0.0`.
- Thông điệp đi khi bật/tắt, A hay B đổi, và khi nạp track khác. Khi đang kéo một mép vòng
  lặp, mỗi một phần mười giây đi tối đa một thông điệp, và giá trị cuối luôn được gửi.
- Nó cũng đi một lần ở mỗi dịp cả bộ đi (ở trên). Nó không được gửi lặp theo giờ.
- **Tắt OSC** chặn nó, như chặn thông điệp của các cue. Nó được đếm vào số đã gửi và số không
  gửi được của từng đích.
- Nó chỉ đi tới các đích của máy này, không bao giờ trả về máy gửi lệnh, và không có lệnh nào
  để hỏi nó.

### Show Mode và OSC

Trong Show Mode, ô OSC và COMMAND không sửa được, và các đích, giao diện, cổng và
**Máy được phép gửi** của Cài đặt > OSC bị khóa, cùng với **Gửi OSC**, **Gửi trạng thái** và
**Nghe lệnh**; thật ra cả mục bị khóa, kể cả **Thêm đích**, **Xóa** và **Đặt lại mặc định**.
Thông điệp của các cue vẫn đi, **Tắt OSC** vẫn dùng được, và các lệnh gửi tới cũng vậy, kể
cả âm lượng, nhãn và lưu, trừ `/cuebo/abloop` và `/cuebo/abloop/set`, bị bỏ qua.

### Khi mở một dự án

Nếu **Gửi OSC** đang bật và dự án có thông điệp OSC trong một cue hay một loại cue, một dòng
báo *Dự án này gửi OSC tới* cùng tên các đích của bạn. Chưa có gì được gửi trước khi bạn
phát, và các đích luôn là của bạn, không bao giờ của dự án.

## Video

Mỗi track có thể có tối đa hai video ngoài nhạc. Nhạc luôn đi ra thiết bị âm thanh; video
phát không tiếng và chạy theo nhạc.

### Notes Overlay

Notes Overlay hiện ghi chú của cue vừa qua, cỡ lớn, đè lên video: cue cuối cùng ở tại hoặc
trước kim phát. Cue không có ghi chú thì không hiện gì, kể cả khi cue trước đó có, và trước cue
đầu tiên cũng không hiện gì. Khi bật **Hiện số cue trước ghi chú**, số cue đứng trước
(`12 Đèn khán phòng còn nửa`); cue không có số thì chỉ hiện ghi chú.

Bật hay tắt bằng **Công cụ > Bật Notes Overlay**: nút hình cờ lê ở đầu danh sách track, cạnh
menu dự án. Mục này có dấu chọn khi overlay đang bật. Trên macOS còn có **Tools › Enable Note
Overlay** ở thanh menu; mục đó cũng có dấu chọn như vậy, và không làm gì khi đang mở một hộp
thoại. Nó dùng được cả trong Show Mode, vì chỉ đổi cái được hiện.

**Cài đặt > Video**, nhóm **Notes Overlay**:

| Cài đặt | Lúc đầu | Việc nó làm |
|---|---|---|
| **Hiện Notes Overlay** | tắt | Cùng công tắc với Công cụ > Bật Notes Overlay. |
| **Cỡ chữ (px)** | 48 | Từ 12 tới 200. Số ngoài khoảng bị giữ ở đầu gần nhất khi bạn nhấn Enter hay rời ô. |
| **Thu nhỏ chữ cho vừa khung** | bật | Ghi chú dài quá khung hình được vẽ nhỏ lại cho tới khi vừa, không nhỏ hơn 12 px. |
| **Vị trí** | Dưới | **Trên**, **Giữa** hoặc **Dưới** khung hình. |
| **Màu chữ** | Màu của loại cue | **Màu của loại cue**, **Đen** hoặc **Trắng**. |
| **Hiện số cue trước ghi chú** | bật | Số cue, rồi tới ghi chú. |
| **Màu nền** và **Độ đục của nền (%)** | đen, 70 % | Ô nền sau chữ. 0 % là không có ô, 100 % che hẳn hình phía sau. |

Nhóm **Cửa sổ video** có **Hiện timecode**, **Hiện đếm ngược** và **Hiện logo Cuebo ở góc**,
lúc đầu đều bật; chúng dùng cho cửa sổ video (xem dưới). **Đặt lại mặc định** đưa mục này
về như cũ và giữ chỗ của cửa sổ video. Show Mode khóa mục này.

### Khe Media 2 và Media 3 của track

Nhạc của track là khe chính, track nào cũng phải có. Hộp track có thêm hai nhóm, **Media 2**
và **Media 3**, cho file thứ hai và thứ ba phát cùng nhạc. Mỗi khe nhận một file audio
(`wav`, `mp3`, `flac`, `m4a`, `aac`, `ogg`) hoặc một file video (`mp4`, `m4v`, `mov`, `webm`).
Mỗi nhóm có:

- **Chọn file…** để chọn file, và **Bỏ**;
- **Offset (giây)**, từ −3600 tới 3600, ví dụ `-2.5`: offset dương cho khe bắt đầu muộn hơn
  nhạc, offset âm cho nó bắt đầu sớm hơn, từ giữa file. Offset dời cả hình lẫn tiếng. Số quá
  một giờ bị giữ ở 3600 hay −3600; chữ không phải số làm ô chuyển đỏ và **Xong** chờ tới khi
  sửa đúng;
- một thanh trượt âm lượng, *Âm lượng Media 2* (hay 3), từ −∞ (−60 dB, tắt) tới 0 dB, mỗi
  bước 0,5 dB, lúc đầu là 0 dB; giá trị hiện ngay cạnh, như `−6 dB` hay `−∞`;
- **Tắt tiếng**, tắt tiếng của khe mà vẫn giữ âm lượng của nó;
- **Hiện**, chỉ với file video: tắt đi thì video của khe không được hiện. Tiếng không đổi.

Nhạc cũng có thanh trượt âm lượng riêng, *Âm lượng file chính*, từ −∞ tới 0 dB, nhưng không
có **Tắt tiếng**.

Như các ô khác của hộp, chúng áp dụng khi bạn bấm **Xong**, gộp thành một bước undo. Show Mode
khóa chúng.

**Tiếng.** Tiếng của Media 2 và Media 3 phát cùng nhạc, khớp từng mẫu, dời theo offset của
khe; trước khi khe bắt đầu và sau khi file của nó hết, khe im. Ba nguồn được cộng lại thành
*Nhạc Track* và đi tới đúng các kênh mà [định tuyến](#đầu-ra-âm-thanh) đặt là Nhạc Track
(kênh trái, kênh phải hoặc mono). Khe
không có kênh riêng. Không có gì giữ tổng lại: ba file to cộng lại có thể vượt 0 dBFS và bị
cắt. Hãy xem [đồng hồ mức](#đồng-hồ-mức) và hạ âm lượng khi đèn chuyển đỏ.

- Tiếng của một khe được đọc sau khi nhạc của track đã vào, và không bao giờ giữ **Phát**
  lại. Nó được đọc vào cache trên đĩa dù dài hay ngắn, như track dài hơn 90 phút (file không
  ghi độ dài, hay máy không có thư mục dữ liệu, thì giữ trong bộ nhớ). Trong lúc một khe đang
  được đọc, khe ghi *Đang chuẩn bị… 42%*, trong hộp track và ở Media Line-Up, và khe im; xong
  thì nó vào đúng chỗ, kể cả giữa lúc đang phát. Khe vào giữa lúc đang phát thì im tới khi
  đọc được khối tiếng đầu tiên, rồi fade vào trong 5 ms, nên không lách tách. Như một track,
  một khe dài tối đa 4 giờ.
- Dời kim phát xa trong track thì chờ cả tiếng của các khe, như với nhạc: tối đa 250 ms tính
  chung cho mọi khe. Khe chưa xong lúc đó thì im một lúc rồi vào đúng chỗ.
- Âm lượng và **Tắt tiếng** của một khe thuộc về track của nó: không đổi Media 2 hay Media 3
  của track khác.
- Đổi âm lượng, **Tắt tiếng** hay offset khi đang phát không nạp lại track. Âm lượng hay
  **Tắt tiếng** mới đi dần trong 10 ms, nên không lách tách. Offset mới làm khe fade ra, dời
  đi, rồi fade vào lại ở chỗ mới, chứ không nhảy thẳng.
- Nếu đĩa không đưa kịp tiếng của một khe, chỉ khe đó im một lúc; kim phát và LTC không lệch,
  và thanh dưới cùng ghi *Nhạc bị ngắt: không đọc kịp từ đĩa*, như với nhạc của track.
- [Đồng hồ mức](#đồng-hồ-mức) của khe 1 đo cả tổng, gồm Media 2 và Media 3.
- Cuebo đọc tiếng của video `mp4`, `m4v` và `mov` khi tiếng là AAC-LC (mono hay stereo) hoặc
  PCM. Các trường hợp khác, như file `webm` hay AAC hơn hai kênh, thì video vẫn phát nhưng
  không có tiếng, và track vẫn phát như thường.

Khi không phát được tiếng của một khe, track vẫn phát mà không có khe đó, và khe ghi lý do,
trong hộp track và ở Media Line-Up:

| Lý do | Khe ghi | Nên làm |
| --- | --- | --- |
| Không có tiếng Cuebo phát được: video không có tiếng, hay định dạng tiếng Cuebo không đọc | *File này không có tiếng mà Cuebo phát được* | Lưu lại tiếng thành AAC-LC hay PCM (hoặc thành một file âm thanh riêng). |
| File dài hơn 4 giờ | *File này dài hơn mức Cuebo phát được* | Cắt ngắn file, hay chia nó thành hai track. |
| Không mở được file | *Không mở được file này. Có thể file đã bị chuyển đi hoặc bị xóa.* | Kiểm tra file còn ở chỗ cũ không, rồi chọn lại. |
| Tiếng trong file bị hỏng | *Tiếng trong file này bị hỏng.* | Xuất lại file từ nguồn của nó. |
| Đĩa chứa cache đầy | *Không đủ chỗ trống trên đĩa để chuẩn bị file này.* | Dọn chỗ trên đĩa chứa thư mục dữ liệu của Cuebo, hoặc bấm **Xóa cache**, rồi chọn lại track. |
| Cuebo không bắt đầu đọc được | *Không bắt đầu chuẩn bị file này được.* | Chọn lại track; nếu vẫn vậy, mở lại Cuebo. |

**Hình.** Chỉ một video được hiện, ở vùng video và ở cửa sổ video: khe đầu tiên trong Media 2
và Media 3 là video và đang hiện. File audio ở Media 2 nhường hình cho video ở Media 3. So với
nhạc:

- hình là màn đen cho tới khi video bắt đầu: không có offset thì đó là mẫu đầu tiên của nhạc,
  nên pre-roll là màn đen; offset dương giữ màn đen thêm chừng ấy giây nhạc. Với offset âm thì
  video đã chạy trong pre-roll, và khi dừng ở đầu, hình hiện khung mà nhạc sẽ bắt đầu ở đó
  (chừng ấy giây tính từ đầu file);
- video ngắn hơn nhạc thì giữ khung cuối;
- video dài hơn nhạc thì dừng ở khung lúc nhạc hết.

Video không tìm thấy khi mở dự án có cùng dấu cảnh báo như nhạc bị thiếu trong danh sách
track, với nhãn *Tìm lại các file bị thiếu của …*. Hộp mở ra ghi từng video bị thiếu kèm nút
**Chỉ file Media 2…** hay **Chỉ file Media 3…**; offset, âm lượng, **Tắt tiếng** và ô
**Hiện** của khe giữ nguyên. Chọn lại đúng file đó bằng **Chọn file…** trong hộp track cũng
được tính là đã tìm thấy. Trước đó Cuebo không đọc đường dẫn cũ, và vùng video báo *Không tìm
thấy file video*. File của mỗi khe, offset, âm lượng, tắt tiếng và việc khe có hiện hay không
được lưu trong dự án (phiên bản 8 của [file dự án](../project-file-format.md), tiếng Anh).

Dự án lưu trước bản này có video ở Media 2 hay Media 3 thì mở ra với khe đó đang tắt tiếng,
để nghe như trước: bỏ **Tắt tiếng** để nghe tiếng. File đặt vào khe từ nay về sau thì không
bị tắt tiếng.

### Media Line-Up

Media Line-Up căn Media 2 và Media 3 theo nhạc bằng cách kéo, thay vì gõ offset, và chỉnh âm
lượng của chúng. Bật hay tắt bằng **Công cụ > Media Line-Up** (mục có dấu chọn khi đang bật)
hoặc Ctrl+L (Cmd+L trên Mac), phím này đổi được trong Cài đặt > Phím tắt. Trên macOS còn có
**Tools › Media Line-Up** ở thanh menu; mục đó cũng có dấu chọn như vậy, ghi phím đang đặt
trong Cài đặt và đổi theo khi bạn đổi phím, và không làm gì khi đang mở một hộp thoại. Nó chỉ
đổi cái được hiện, nên dùng được cả trong Show Mode, và mỗi lần mở Cuebo nó đều tắt.

Khi bật, dưới dạng sóng có một làn cho mỗi khe Media 2 và Media 3 có file của track đang
chọn: một thanh từ chỗ khe bắt đầu tới chỗ khe hết, ghi tên khe và tên file. Khe có tiếng mà
Cuebo đọc được thì vẽ dạng sóng trong thanh; video không đọc được tiếng thì giữ thanh trơn.
Khe bị ẩn vẫn có làn, vẽ mờ. File mà Cuebo chưa đọc được độ dài thì có thanh mờ chạy tới hết
track; vẫn kéo được. Mỗi làn còn có thanh trượt âm lượng của khe và nút **M** (*Tắt tiếng
Media 2*), và ghi *Đang chuẩn bị… n%*, hay lý do không phát được tiếng của khe (xem bảng ở
trên), khi có chuyện đó.

- Kéo thanh sang ngang để dời khe, cả hình lẫn tiếng. Offset bám vào khung hình của track;
  giữ Shift thì đi từng mili giây. Dời chưa tới 3 pixel thì không dời gì.
- Offset luôn nằm trong −3600 tới 3600 giây, như trong hộp track.
- Thanh đi theo con trỏ, và dự án chỉ đổi một lần, lúc thả chuột: một bước undo. Nhấn Esc
  trong lúc kéo thì thanh về chỗ cũ và không đổi gì.
- Chọn track khác, tắt Media Line-Up hay bật Show Mode trong lúc kéo thì lần kéo dừng lại và
  không đổi gì. Trong Show Mode không kéo được thanh.
- Kéo trên thanh không dời kim phát và không đổi các cue đang chọn.
- Kéo âm lượng rồi thả là một bước undo, bấm **M** cũng vậy. Cả hai đổi tiếng ngay, kể
  cả khi đang phát, không lách tách, không ngắt. Show Mode khóa chúng, như khóa các thanh.

### File Cuebo phát được

Cuebo nhận file video `mp4`, `m4v`, `webm` và `mov`. Hình có phát được hay không tùy codec
của webview trong hệ điều hành, không tùy Cuebo: Windows dùng WebView2, macOS dùng WebKit,
Linux dùng WebKitGTK. Webview chỉ phát hình. Tiếng của video do chính Cuebo đọc và phát cùng
nhạc (xem [Media 2 và Media 3](#khe-media-2-và-media-3-của-track)).

Khi một file không phát được, vùng video báo *Không phát được video này:* kèm tên file. Nhạc, LTC,
MIDI Timecode, Art-Net và OSC vẫn chạy như cũ.

**Linux** phát video qua GStreamer. Trên Ubuntu 24.04, cài thêm hai gói:

```
sudo apt install gstreamer1.0-plugins-bad gstreamer1.0-libav
```

H.264 cần `gstreamer1.0-libav`. Thiếu hai gói này thì không video nào phát được, kể cả VP9
trong WebM dù GStreamer đứng riêng đọc được. Có hai gói, trên Ubuntu 24.04, một file `mp4`
H.264 và một file `webm` VP9 đều phát được trong lần thử, và mỗi lần dời kim phát video đều
tới đúng khung, mất 17 tới 34 ms (lần dời đầu ngay sau khi bắt đầu phát mất khoảng 0,1 tới 0,2
giây).

### Vùng video

Khi track đang chọn có video đang hiện, vùng dưới dạng sóng hiện video đó: khe đầu tiên trong
**Media 2** và **Media 3** là video và đang hiện. Cue kế và đếm ngược thu lại thành một dải
dưới khung hình, kèm nút **Mở cửa sổ video** (**Đóng cửa sổ video** khi nó đang mở), và Notes
Overlay được vẽ đè lên hình. Track không có video thì vùng này giữ như cũ, với thông tin track
hay Timeline Breakdown.

Cuebo nhắm giữ video lệch nhạc không quá 40 ms khi đang phát (một khung ở 25 fps; mọi frame
rate đều là 40 ms đó), và tới đúng hình trong nửa giây sau khi dời kim phát, đổi track hay
nhảy trong lúc chạy theo timecode. Nó chỉ dời hình khi lệch quá 80 ms, hoặc lệch từ 40 tới 80
ms nhiều lần liền, để video đang chạy đều không bị dừng vô cớ. Khi video còn đang nhảy tới chỗ
mới hay chưa có hình, Cuebo không bảo nó nhảy nữa, và hai lần bảo nhảy cách nhau ít nhất 100
ms, để file nạp chậm không bị bảo nhảy đi nhảy lại. Việc này chưa được đo trên máy thật.

### Cửa sổ video

Video cũng có thể ra một cửa sổ riêng, để đưa sang màn hình khác. Mở hay đóng nó bằng
**Cửa sổ > Cửa sổ video** (nút hình cửa sổ ở đầu danh sách track; mục này có dấu chọn khi cửa sổ
đang mở), bằng nút trong vùng video, hoặc bằng một phím bạn đặt cho **Mở hoặc đóng cửa sổ video**
trong Cài đặt > Phím tắt (lúc đầu không có phím). Trên macOS còn có **Window › Video Window**
ở thanh menu; mục đó không có dấu chọn, ghi phím bạn đặt (trừ phím dấu câu như `,`, phím cách và phím sau F12), lúc nào
cũng bấm được, và không làm gì khi đang mở một hộp thoại. Chỉ có một cửa sổ video. Nó chỉ có trong ứng dụng desktop, không có khi chạy trong
trình duyệt.

- Nó mở ở màn hình và chỗ lần trước. Nếu chỗ đã lưu không còn vừa màn hình đó, nó mở giữa màn
  hình đó; nếu màn hình đó không còn cắm, nó mở giữa màn hình chính. Không bao giờ mở ra ngoài
  màn hình. Wayland trên Linux không chỉ màn nào là màn chính, nên ở đó là màn hình đang có
  cửa sổ chính (hoặc màn hình đầu tiên trong danh sách của hệ thống khi không biết cửa sổ chính
  ở đâu); Wayland cũng có thể không cho Cuebo đặt cửa sổ về chỗ cũ.
- Bấm đúp vào nó hoặc nhấn F để toàn màn hình; Esc để thoát toàn màn hình. Thoát toàn màn hình
  bằng nút hay phím của hệ điều hành cũng được nhận ra. Cửa sổ đóng khi đang toàn màn hình thì
  lần sau mở lại toàn màn hình.
- Nó hiện video của track đã nạp để phát, thường là track đang chọn: cùng khe với vùng video,
  khe đầu tiên trong Media 2 và Media 3 là video và đang hiện. Track không có video thì hiện
  *Track này không có video*.
- Nó nhận tối đa 20 000 cue của một track và 256 loại cue, và mỗi nhãn, ghi chú hay tên file
  tối đa 4096 byte. Track nhiều hơn thế thì cửa sổ hiện 20 000 cue đầu và các chữ dài bị cắt
  bớt, và cửa sổ chính báo một lần cho track đó. Khi không cập nhật được cửa sổ, một thông báo
  nói lý do và Cuebo thử lại trong vòng một giây. Khi không mở hay đóng được cửa sổ, thông
  báo cũng nói lý do.
- Dưới hình: timecode, và nhãn (hoặc số) của cue kế kèm đếm ngược, mỗi thứ bật tắt ở Cài đặt >
  Video, nhóm **Cửa sổ video**. Đè lên hình: Notes Overlay, khi đang bật.
- Góc trên bên phải: logo Cuebo, đè lên hình, cách mép phải và mép trên 5 % cửa sổ, cao 44 px
  khi cửa sổ cao 1080 px; logo to nhỏ theo cửa sổ và không nhận cú bấm nào.
- Không có gì trong cửa sổ video làm đổi dự án. Nó không có menu chuột phải và không nạp lại
  được. Nó chỉ có một việc chỉnh là toàn màn hình; Show Mode không khóa việc đó, cũng không khóa
  nút và menu mở hay đóng cửa sổ.
- Thoát Cuebo thì nó đóng theo. Đóng cửa sổ chính chỉ hỏi *Thoát khi đang phát?* trước
  khi Show Mode bật và nhạc đang phát; còn lại thì chỉ hỏi về thay đổi chưa lưu.

### Đo độ lệch giữa video và nhạc

Làm một track thử có tiếng click ngắn trong nhạc và một chớp sáng trong video ở cùng thời điểm,
và đặt một cue ở đó. Phát nó, rồi quay màn hình cùng lúc với âm thanh (phần mềm quay màn hình có
thu tiếng hệ thống, hoặc điện thoại quay màn hình và loa). Mở bản quay trong phần mềm dựng
video, đi từng khung và đếm số khung giữa chớp sáng và tiếng click. Cuebo nhắm tới không quá
40 ms, ở mọi frame rate (xem [Vùng video](#vùng-video)); nếu video lúc nào cũng trễ hay sớm cùng
một khoảng, đặt khoảng đó làm offset của khe.

## Chạy show

### Khi hết track

Khi nhạc của một track hết, track có thể làm một trong ba việc:

| Lựa chọn | Điều xảy ra |
|---|---|
| **Dừng** | Việc phát dừng ở cuối track. Đây là cách Cuebo vẫn chạy từ trước, và là cài đặt lúc đầu. |
| **Phát track kế** | Track kế được chọn và phát tiếp, nhạc không ngắt quãng. |
| **Chuyển sang track kế rồi chờ** | Track kế được chọn và dừng ở đầu pre-roll của nó. Bấm Phát để chạy nó. |

Đặt cho mọi track ở **Cài đặt > Track** (*Khi hết track*), và đặt riêng cho một track trong
hộp thoại track. Ở đó, *Theo Cài đặt* làm theo cài đặt chung và ghi rõ lựa chọn nó đang chỉ
tới. Lựa chọn thuộc về track đang hết, và lựa chọn riêng của một track được lưu trong dự án.
Nếu bạn đổi nó khi track đang phát thì lựa chọn mới có hiệu lực ngay.

*Track kế* là track nằm ngay dưới trong danh sách track. Track cuối không có track kế, và
track mà track kế không có nhạc để phát (không có file, không tìm thấy file, hoặc file rỗng)
cũng vậy: track chỉ dừng ở cuối.

Trong lúc Cuebo chạy theo timecode vào, không việc nào trong ba việc đó xảy ra: khi timecode
chạy quá cuối track, Cuebo đứng ở cuối track và chờ timecode (xem
[Follow và Chase](#follow-và-chase)). Nếu bạn thôi chạy theo lúc nó đang đứng đó, track vẫn ở
cuối, kể cả khi bật **Quay về điểm bắt đầu khi dừng**, và việc track làm khi hết không chạy
lúc đó; bấm Phát thì track phát lại từ đầu, như Phát ở cuối mọi track.

Với **Phát track kế**:

- Cuebo đọc trước track kế trong lúc track đầu phát, nên việc chuyển không phải chờ. Nếu
  track kế dài và chưa đọc xong lúc track đầu hết, Cuebo vẫn chuyển sang nó và chạy nó ngay
  khi xong. Điều này đúng khi dạng sóng của track kế đã hiện ra. Nếu bạn vừa mở dự án rồi
  phát ngay một track ngắn, và track đó hết trước khi dạng sóng của track kế hiện ra, thì
  Cuebo chưa biết track kế và dừng ở cuối.
- Nhạc không bị cắt và không lặp mẫu nào ở chỗ chuyển. Track kế bắt đầu bằng pre-roll của
  chính nó: nhạc im trong khoảng đó trong khi timecode chạy.
- Timecode nhảy sang offset của track kế, có thể là bất kỳ giá trị nào: track 1 ở
  `01:00:00:00` và track 2 ở `02:00:00:00` thì timecode đi từ cuối track 1 thẳng tới
  `02:00:00:00` trừ pre-roll của track 2. LTC bắt đầu lại ở biên khung đầu tiên của track
  mới, MIDI Timecode gửi một gói full-frame, và Art-Net đi theo.
- Danh sách track chọn track kế, dạng sóng và đồng hồ đổi sang nó.
- **Quay về điểm bắt đầu khi dừng** không áp dụng ở chỗ chuyển.
- Định tuyến, âm lượng nhạc và mức LTC giữ nguyên.

Cuebo không bao giờ chuyển sang một track mà bạn vừa rời đi. Nếu bạn chọn track khác trước
khi hết, track đó phát tiếp theo lựa chọn riêng của nó; và nếu bạn đổi track kế (file,
offset hoặc vị trí trong danh sách), thay đổi có hiệu lực ngay.

Bộ nhớ chỉ giữ hai track: track đang phát và track sau nó. Track dài hơn 90 phút thì phát từ
cache trên đĩa (xem [Track dài](#track-dài)). Track kế dài chưa có trong cache được đọc trong
lúc track này phát, và thanh dưới cùng ghi *Track kế: đang chuẩn bị nhạc… n%*; nếu nó chưa xong
lúc chuyển, Cuebo chuyển sang nó và chờ tới khi xong rồi mới phát, và **Tạm dừng** hủy việc
chờ đó (xem [Track dài](#track-dài)).

### Show Mode

Show Mode khóa dự án để một phím hay cú bấm nhầm không làm đổi gì trong lúc chạy
show. Bật bằng nút khóa cạnh nút **Vòng lặp A–B** trên thanh dưới cùng, hoặc
bằng một phím bạn tự gán (xem bên dưới). Khi bật, thanh dưới cùng ghi **Show Mode** và
nút sáng lên. Mỗi lần mở Cuebo nó đều tắt: nó không bao giờ được lưu.

Khi nó bật, **không gì trong dự án đổi được**:

- Không thả, dời, sao chép, đặt nhãn, đánh số, đặt fade, cắt, dán hay xóa cue, dù bằng phím,
  chuột hay bảng cue. Bấm vào một loại cue không thả cue nào.
- Không thêm, thả vào cửa sổ, đổi tên, đổi màu, sắp xếp lại, chỉ lại file hay xóa track
  được, và hộp thoại track không mở.
- Không đổi hay nạp được loại cue và template, và không nhập được gì.
- Undo và redo không làm gì.

Bật Show Mode cũng tắt [vòng lặp A–B](#vòng-lặp-ab), và vòng lặp bị khóa trong lúc Show Mode
bật.

Những việc này vẫn chạy: Phát, Tạm dừng, thanh vị trí và dời kim phát, đi tới cue (các phím
cue, **Tới cue**), chọn track, **Quay về điểm bắt đầu khi dừng**, Timeline Breakdown, Lưu, mở
dự án và Cài đặt (để vẫn sửa được thiết bị âm thanh giữa buổi diễn). Chọn track và cue, và
sao chép cue, cũng chạy, và cả **Xuất cue…** (Mod+Shift+E), **Lưu template…** và ba mục
**Xuất file âm thanh**: chúng chỉ đọc dự án. Trong menu dự án chỉ **Nhập cue…**, **Nạp
template…** và **Sửa mọi track…** bị tắt.

Tắt Show Mode khi nhạc đang phát thì hỏi trước: *Tắt Show Mode khi đang phát?*,
với **Tắt** và **Hủy**. Đóng cửa sổ hay thoát khi nhạc đang phát trong Show Mode thì
hỏi *Thoát khi đang phát?*, trước câu hỏi về thay đổi chưa lưu nếu có. Bấm đúp một
file `.cuebo` khi đang ở Show Mode, dù nhạc có phát hay không, thì hỏi *Mở dự án khác
khi đang ở Show Mode?*, cũng trước câu hỏi về thay đổi chưa lưu; **Mở…** trong menu dự
án không hỏi câu này. **Hủy** là nút đang giữ bàn phím, nên nhấn Enter là ở lại.

Show Mode lúc đầu không có phím. Để gán, mở **Cài đặt > Phím tắt** và bấm vào
*Bật hoặc tắt Show Mode* (xem [Đổi phím](#đổi-phím)).

## Loại cue

Loại cue là một bộ phận hay một kiểu cue: Lighting, Sound, Video… Dự án mới có sẵn bảy
loại: Lighting, Sound, Video, Pyro, Choreo, Notes và Standby.

Thanh trên dạng sóng có mỗi loại đang hiện trên track đang chọn một phím. Mười loại đầu mang
phím số để thả cue của loại đó (1 đến 9, rồi 0), nên các phím số đi theo track đang chọn.

- **Thả cue:** bấm vào một loại. Cue nằm ở khung dưới kim phát trên track đang chọn và
  được chọn. Khi kim phát ở trong pre-roll, cue nằm ở khung đầu của nhạc. Nếu ở khung đó
  đã có cue cùng loại thì cue có sẵn được chọn. Loại đã khóa không thả cue.
- **Solo:** Alt/Option-bấm một loại để chỉ xem cue của nó. Alt/Option-bấm thêm loại khác
  để thêm vào, hoặc bấm loại đang solo để bỏ ra; bỏ loại cuối cùng thì thoát solo. Các loại
  khác bị làm mờ và bấm vào không làm gì. Nút **S** ở đầu thanh để thoát solo;
  Alt/Option-bấm **S** để bỏ hết lựa chọn mà vẫn ở solo. Solo không được lưu và tự thoát
  khi đổi track hoặc mở trình sửa loại cue.

**⋯ › Sửa loại cue…** liệt kê mọi loại, kể cả loại đang ẩn. Ở mỗi dòng bạn đổi tên (nhấn
Enter hoặc rời ô), chọn màu, bỏ dấu **Hiện** để ẩn (cue của loại đó rời dạng sóng và bảng
cue, phím số của các loại sau dồn lên), đánh dấu **Khóa** để giữ cue của nó khỏi bị sửa,
đưa lên, đưa xuống, hoặc xóa. **⋯ › Loại mới** mở cùng hộp thoại, con trỏ đặt sẵn ở ô tên
loại mới. Tên loại không được trùng (không phân biệt hoa thường) và dài tối đa 40 ký tự.
Xóa một loại đang có cue thì Cuebo hỏi trước, và xóa luôn các cue đó. Loại đang khóa thì
không xóa được: mở khóa trước đã. Mỗi thay đổi là một bước undo.

### Ẩn hay hiện theo từng track

Loại cue có thể ẩn hay hiện theo từng track, hoặc chung cho cả dự án.

- **Theo track** là cách một dự án mới bắt đầu. Khi đó ô **Hiện** trong trình sửa loại cue chỉ
  ẩn hay hiện loại đó trên track đang chọn; chưa chọn track nào thì không đổi được. Track mới
  ẩn những gì track đang chọn ẩn (không có track nào được chọn thì mọi loại đều hiện), và loại
  cue mới hiện trên mọi track.
- **Chung cho cả dự án** là cách một dự án lưu trước khi có tính năng này được mở ra, nên nó
  trông như cũ. Khi đó ô **Hiện** ẩn hay hiện loại đó trên mọi track.
- **⋯ › Ẩn/hiện loại cue theo từng track** trong menu loại cue có dấu chọn khi đang theo track,
  và chuyển qua lại giữa hai cách. Cái gì đang hiện trên một track thì vẫn hiện ở đó: chuyển
  sang theo track thì mọi track nhận những gì dự án đang ẩn, còn chuyển sang chung cho cả dự án
  thì một loại chỉ bị ẩn khi nó đang ẩn trên mọi track.
- **⋯ › Chỉ hiện các loại cue đang dùng** chỉ hiện các loại có cue và ẩn các loại còn lại:
  theo track thì mỗi track hiện các loại nó có cue; chung cho cả dự án thì hiện các loại mà
  có track nào đó có cue.
- **⋯ › Chép ẩn/hiện loại cue sang mọi track** làm mọi track ẩn đúng những gì track đang chọn
  ẩn, và hiện những gì nó hiện. Lệnh tắt khi đang chung cho cả dự án hoặc chưa chọn track nào.
- Mỗi lệnh này là một bước undo, và Show Mode khóa chúng. Chúng không có phím tắt.
- Trên macOS, cả ba còn nằm trong menu **Track**, với tên tiếng Anh. Mục ở đó không có dấu
  chọn: menu loại cue mới cho biết chế độ đang dùng. Khi Show Mode bật, mục ở menu macOS vẫn
  bấm được nhưng không có gì xảy ra.
- Cue của loại bị ẩn trên track của nó thì không chọn được và không gửi OSC. Loại bị ẩn trên
  một track thì không thả được cue ở track đó, dán vào track đó thì bỏ các cue của loại ấy,
  và nhập vào track đó thì bỏ các dòng của loại ấy. Khi hộp thoại xuất mở ra, một loại được
  chọn sẵn khi nó hiện trên ít nhất một track đang được chọn.

### Template

Template là một danh sách loại cue, gồm tên và màu, lưu trên máy để bắt đầu các dự án
khác.

- **⋯ › Lưu template…** trong menu dự án hỏi một cái tên rồi lưu mọi loại cue của dự án,
  kể cả loại đang ẩn, theo đúng thứ tự. Tên trùng một template đã có thì hỏi trước khi
  thay. Tên không được chứa `/ \ : * ? " < > |`, không được bắt đầu hay kết thúc bằng
  khoảng trắng hoặc dấu chấm, không được là tên thiết bị như `CON` hay `COM1`, và dài tối
  đa 80 ký tự.
- **⋯ › Nạp template…** thêm các loại của template mà dự án chưa có (so tên, không phân
  biệt hoa thường), thành một bước undo. Một thông báo cho biết đã thêm mấy loại.
- Ở màn hình khởi động, chọn template trong ô **Loại cue** trước khi bấm **Dự án mới**.
- Trên macOS cả hai còn nằm trong menu **File**, với tên tiếng Anh **Save Template…** và
  **Load Template…**. Hai mục lúc nào cũng bấm được, nhưng không làm gì khi đang mở một hộp
  thoại, và **Load Template…** không làm gì trong Show Mode.

Mỗi template là một file `.cuebo-template` trong thư mục `Cuebo/Templates` của thư mục
Documents. Chép file sang thư mục đó trên máy khác để dùng ở đó.

### Cue trên dạng sóng

Mỗi cue hiện trên dạng sóng là một ghim và một vạch màu của loại, đặt ở mẫu đầu của khung
cue. Cue có fade kèm một tam giác mờ chạy từ cue tới hết fade.

- **Chọn:** bấm vào ghim. Cmd/Ctrl-bấm để thêm cue vào vùng chọn hoặc bỏ ra; Shift-bấm
  để chọn mọi cue từ cue bấm trước tới cue này. Bấm vào chỗ trống trên dạng sóng thì kim
  phát dời tới đó và vùng chọn được bỏ; nếu đang giữ Shift thì chỉ dời kim phát, vùng chọn
  giữ nguyên.
- **Chọn bằng khung:** kéo trên chỗ trống của dạng sóng. Một khung mờ đi theo con trỏ; thả
  chuột thì các cue có ghim nằm trong khung được chọn, thay cho vùng chọn cũ; giữ Shift để
  cộng thêm vào vùng chọn. Khung dừng ở mép dạng sóng, và Escape bỏ khung mà không đổi vùng
  chọn. Dời chưa tới 4 px là một cú bấm. Chọn bằng khung vẫn dùng được trong Show Mode.
- **Dời:** kéo ghim. Mọi cue đang chọn dời cùng một số khung; cả nhóm dừng lại khi cue
  đầu chạm đầu nhạc hoặc cue cuối chạm cuối nhạc, hoặc khi một cue nối tiếp bị đẩy theo chạm
  cuối nhạc. S và Alt+← / Alt+→ cũng dừng ở đó. Kim phát đi theo cue đang kéo; giữ Ctrl
  trong lúc kéo để làm ngược lại. Lần kéo bị hệ thống hủy (chẳng hạn cửa sổ khác giành con
  trỏ) thì cue và kim phát về chỗ cũ.
- **Sao chép:** giữ Alt/Option khi bắt đầu kéo. Cue cũ ở yên, các bản sao được chọn.
  Bản sao rơi trúng một cue cùng loại thì không được tạo, cue đang khóa cũng không
  được sao, và Cuebo báo có bao nhiêu cue bị bỏ.
- **Sửa:** bấm đúp vào ghim để mở ô NHÃN của cue đó trong bảng cue.
- Cue của loại đã khóa không dời được. Cả một lần kéo là một bước undo.

### Bảng cue

Bảng bên phải liệt kê cue của track đang chọn theo thời gian: **TIME** (timecode của cue,
đã cộng offset), **CUE** (số cue), **LOẠI CUE**, **NHÃN**, **FADE** và **GHI CHÚ**. Dòng của
cue tại hoặc ngay trước kim phát được đánh dấu, và khi đang phát thì bảng tự cuộn để dòng
đó luôn trong tầm nhìn.

- Bấm vào một dòng để chọn cue đó; Cmd/Ctrl-bấm và Shift-bấm như trên dạng sóng. Bấm vào
  ô thời gian để đưa kim phát tới cue đó.
- Bấm đúp vào một ô, hoặc bấm vào ô rồi nhấn Enter, để sửa. Enter áp dụng, Esc trả lại giá
  trị cũ. Tab và Shift+Tab áp dụng rồi sang ô kế hoặc ô trước; mũi tên lên xuống áp dụng
  rồi sang cùng ô ở dòng trên hoặc dưới. Nếu Cuebo không dùng được điều bạn gõ, ô vẫn mở
  và báo lý do. Bấm ra ngoài ô thì giá trị dùng được được giữ, giá trị không dùng được bị
  bỏ. Cue của loại đã khóa không sửa được.
- **TIME** nhận timecode như bảng đang hiện, đã cộng offset của track: `HH:MM:SS:FF`, dùng
  `;` trước số khung cũng được. Cuebo trừ offset, dời cue tới đó như khi kéo ghim, sắp lại
  bảng và giữ cue đang chọn; mỗi lần là một bước undo. Giờ trước đầu track, sau cuối track,
  hay một số khung mà drop-frame bỏ qua thì bị từ chối kèm lý do; giờ làm một cue nối tiếp
  của cue này rơi sau cuối track cũng bị từ chối. Khi Cuebo chưa biết độ dài của nhạc (file
  mất hoặc không đọc được), nó không biết đâu là cuối: giờ muộn hơn vẫn được nhận, như khi
  kéo ghim. Giờ của cue nối tiếp lấy theo cue nó đi sau, nên ô TIME của nó không sửa được.
  Mũi tên lên xuống đi từ ô TIME sang ô TIME theo thứ tự mới của bảng, bỏ qua các cue nối
  tiếp; Tab sang ô đầu của dòng.
- **CUE** nhận số như `12` hoặc `12.5`. Gõ `10+1` để đánh số cue này là 10 và các cue cùng
  loại phía dưới là 11, 12…; khi đang chọn nhiều dòng thì các cue đang chọn được đánh số,
  theo thứ tự thời gian. Số sau `+` là bước: `10+5` cho 10, 15, 20, còn `10+0.5` cho 10,
  10.5, 11. Bước 0 bị từ chối.
- **LOẠI CUE** mở danh sách các loại cue của dự án: chọn bằng mũi tên hay bằng chuột, rồi
  Enter áp dụng, Esc giữ loại cũ. Khi đang chọn nhiều dòng thì mọi cue đang chọn đổi sang
  loại mới, thành một bước undo. Loại đã khóa không có trong danh sách. Cue giữ thời điểm,
  số, nhãn, fade, ghi chú và lệnh OSC riêng; ô OSC để trống thì từ đó gửi lệnh của loại mới.
  Cue mà loại mới đã có một cue ở cùng thời điểm thì giữ nguyên. Cue nối tiếp vẫn ở chỗ cũ
  và đi theo cue ngay trước nó trong loại mới; không có cue đó, hoặc không độ trễ nào từ 0
  đến 3600 giây giữ được nó ở chỗ cũ (ví dụ cue trước có fade dài), thì nó thành cue TC. Các
  cue nối tiếp khác theo luật thường, đi theo cue ngay trước nó cùng loại: cue từng đi theo
  cue vừa đổi trong loại cũ thành cue TC tại chỗ, còn cue của loại mới nằm sau nó thì giờ
  đi theo nó và dời theo độ trễ của mình. Cue sang một loại đang ẩn trên track này thì biến
  khỏi bảng.
- **FADE** nhận số giây: `2` là fade lên trong 2 giây, `1/2` là lên 1 giây và xuống 2 giây,
  `+` là fade tới cue kế cùng loại. Dấu phẩy thập phân cũng dùng được. Fade dài tối đa 3600
  giây; dài hơn thì bị từ chối với lời *Fade dài tối đa 3600 giây.*
- Kéo mép tiêu đề cột để đổi độ rộng. Cuebo nhớ độ rộng cho mọi track và mọi dự án.
- Trỏ chuột vào một ô để xem trọn chữ khi ô quá hẹp.
- Ctrl+F (Cmd+F trên Mac) mở ô tìm phía trên bảng. Khi bạn gõ, bảng chỉ còn các cue có chữ
  đó trong NHÃN, GHI CHÚ hoặc CUE. Không phân biệt hoa thường hay dấu tiếng Việt, và đ được
  tính là d: `dao cu` tìm ra *Đạo cụ*. Không còn cue nào khớp thì bảng báo vậy. Ô tìm còn
  hiện khi còn chữ; Esc xóa chữ, đóng ô và đưa bàn phím về bảng. Chỉ bảng bị lọc: dạng sóng,
  Timeline Breakdown và việc xuất cue vẫn có mọi cue. Khi đang tìm, Ctrl+A (Cmd+A) chỉ chọn
  các cue đang hiện trong bảng, và `10+1` trong ô CUE chỉ đánh số các cue đó. Khi bắt đầu tìm,
  các cue đang chọn mà bảng ẩn đi thì thôi được chọn. Thả cue, phím `L` hay `F`, hoặc bấm đúp
  vào ghim, cho một cue đang bị ẩn vì tìm, sẽ xóa chữ tìm trước; dán cue mà ô tìm sẽ ẩn đi
  cũng vậy.
- Khi đúng một cue được chọn, khung dưới bảng hiện **NHÃN** và trọn **GHI CHÚ** của nó. Ghi
  chú có thể nhiều dòng: Enter xuống dòng. Bấm ra ngoài ô, hoặc Ctrl+Enter (Cmd+Enter trên
  Mac), để áp dụng thành một bước undo; với nhãn thì Enter cũng áp dụng. Esc trả lại chữ cũ.
  Esc, Enter và Ctrl+Enter đưa bàn phím về dòng của cue. Chọn cue khác thì chữ đã gõ vẫn được
  giữ, và *Tạm dừng khi đặt nhãn* cũng dừng nhạc khi bạn gõ ở đây, như trong một ô.
  Cue của loại đã khóa thì hai ô chỉ đọc. Trong bảng, xuống dòng của ghi chú hiện thành dấu
  cách, và Enter, F2 hay bấm đúp vào ô GHI CHÚ đó sẽ mở ghi chú trong khung để giữ các dòng;
  Tab đi qua ô đó. Notes Overlay hiện ghi chú theo từng dòng và file CSV giữ các dòng; file
  TAB hay MagicQ ghi chúng thành dấu cách.

**Dùng bảng cue bằng bàn phím.** Với Tab, cả bảng là một điểm dừng: Tab tới một ô, là ô bạn
đứng lần trước, không thì ô TIME của cue hiện tại. Từ đó:

| Phím | Tác dụng |
|---|---|
| ← / → | Ô bên trái hoặc bên phải |
| ↑ / ↓ | Cùng ô ở dòng trên hoặc dòng dưới; cue đó được chọn |
| Home / End | Ô đầu hoặc ô cuối của dòng |
| Enter hoặc F2 | Sửa ô; Esc trả lại giá trị cũ và về lại ô |

Trong bảng, ↑ và ↓ chỉ chọn cue: không dời kim phát, ← và → cũng không dời kim. Có Shift, Alt
hay Mod thì mũi tên làm như ở chỗ khác (dời kim phát hay dời cue), và Space với các phím số
vẫn chạy.

### Cue nối tiếp

Một cue có thể đi theo cue khác thay vì đứng ở một thời điểm riêng: nó nằm sau cue kia một
khoảng đã đặt, dù cue kia ở đâu. Cách này giữ cho cue luôn đúng, ví dụ cue phải đến một giây
sau cue khác hoặc sau fade của nó, khi cue đầu bị dời.

Bật **TRIGGER và TRIGDELAY** trong **Cài đặt > Cue** (lúc đầu tắt) để có thêm hai cột trong
bảng cue:

| Ô | Chứa gì |
|---|---|
| **TRIGGER** | **TC**: cue có thời điểm riêng, như mọi cue trước đây. **F/O With**: cue nằm **TRIGDELAY** giây sau cue nó đi theo. **F/O After**: cue nằm sau fade của cue nó đi theo, cộng **TRIGDELAY** giây. |
| **TRIGDELAY** | Độ trễ tính bằng giây, từ 0 đến 3600 (dấu phẩy dùng được làm dấu thập phân; để trống là 0). Với cue TC ô này trống và Tab đi qua nó. |

- Cue mà một cue đi theo là cue ngay trước nó, cùng track và cùng loại cue. Cue đầu tiên của
  một loại không có cue để theo, nên TRIGGER của nó chỉ có TC.
- *F/O After* chờ fade dài hơn trong fade lên và fade xuống của cue kia. Nếu fade của cue đó
  là `+` (fade tới cue kế), nó tính là không có fade.
- Cue nối tiếp luôn nằm sau cue nó theo ít nhất một khung, và không bao giờ vượt qua cue kế
  cùng loại không phải cue nối tiếp: nó dừng ở một khung trước cue đó. Nhiều cue nối tiếp bị
  dồn lại vẫn cách nhau một khung.
- Chọn F/O With hay F/O After cho một cue đã có thời điểm thì TRIGDELAY lấy theo khoảng cách
  hiện tại, nên cue không nhảy. Chọn lại TC thì cue ở yên chỗ cũ.
- Xóa cue mà một cue đang theo thì cue đó thành cue TC, giữ nguyên chỗ.
- Kéo hay đẩy một cue nối tiếp trong khi cue nó theo đứng yên thì TRIGDELAY đổi theo chỗ mới;
  kéo nó tới trước hoặc trùng cue kia thì nó thành cue TC. Dời cả hai cùng lúc thì độ trễ
  không đổi.
- Cue mới đặt vào giữa một cue và cue nối tiếp của nó trở thành cue mà cue nối tiếp theo.
  Cue nối tiếp được dán đi theo cue đứng trước chỗ dán, hoặc thành cue TC nếu không có cue
  nào. **Nhập cue…** luôn tạo cue TC, và **Xuất cue…** ghi thời điểm mỗi cue đang ở, ở cột
  TIME.
- Trên dạng sóng, một vạch nối mỗi cue nối tiếp tới cue nó theo, cùng màu loại cue.
- Hai ô này không sửa được khi bật [Show Mode](#show-mode), như các ô khác.

### Phím cho cue, sao chép và dán

- **1 đến 9 và 0** thả cue của mười loại đang hiện đầu tiên tại kim phát. Giữ phím chỉ thả
  một cue.
- **↑ và ↓** đưa kim phát tới cue trước hoặc cue sau và chọn nó. Trong chính bảng cue thì chúng
  chỉ chọn (xem [Bảng cue](#bảng-cue)).
- **S** dời các cue đang chọn để cue đầu tiên nằm đúng kim phát; các cue kia giữ khoảng
  cách với nó.
- **Alt+← và Alt+→** dời các cue đang chọn cùng kim phát một khung; thêm Shift là mười
  khung. **Ctrl+Shift+← và →** (Cmd+Option trên Mac) dời chúng năm giây.
- **L** và **F** mở ô nhãn hoặc ô fade của cue: cue đang chọn nếu chỉ chọn một, không thì
  cue tại hoặc ngay trước kim phát. F không làm gì khi cột FADE đang ẩn trong **Cài đặt >
  Cue**; L thì dùng được dù cột nào đang hiện.
- **Mod+X, Mod+C và Mod+V** cắt, sao chép và dán các cue đang chọn; trên macOS, menu Edit
  cũng vậy. Cue dán vào track đang chọn, cue đầu tiên nằm ở kim phát, và được chọn sẵn. Cue
  bị bỏ, và Cuebo báo bao nhiêu cue bị bỏ, khi nó rơi ra sau cuối track, rơi trúng một cue
  cùng loại ở cùng khung, hoặc thuộc loại đang khóa, đang ẩn trên track đang chọn hay nằm
  ngoài solo. Loại nào dự án chưa có thì được thêm, trừ khi đang solo. Cắt chỉ lấy các cue
  nó xóa, nên cue khóa ở nguyên chỗ và không bị chép. Cue sao chép cũng nằm trên clipboard
  dưới dạng chữ, mỗi cue một dòng, các ô Track, Time, Cue, Type, Label, Fade, Note cách nhau
  bằng tab, dán thẳng vào bảng tính được.
- **Mod+G** mở hộp *Tới cue*: gõ số cue rồi Enter để đưa kim phát tới cue đó trên track
  đang chọn.

Muốn gõ nhãn ngay khi thả cue, bật **Đặt nhãn khi tạo cue** bằng Ctrl+Shift+L
(Cmd+Option+L trên Mac). Enter giữ nhãn; Esc giữ cue mà không có nhãn. Muốn nhạc dừng khi
bạn gõ vào bất kỳ ô nào của bảng, bật **Tạm dừng khi đặt nhãn** bằng Ctrl+Shift+P
(Cmd+Option+P trên Mac); nhạc phát tiếp khi ô đóng lại, và bấm nút Phát lúc đó thì nhạc vẫn
phát. Mỗi lần bật tắt, Cuebo báo trạng thái mới.

### Nhập cue

**⋯ › Nhập cue…** trong menu dự án, hoặc Mod+Shift+I, đọc một file CSV hoặc TAB, hay một
timecode grandMA2 hoặc grandMA3, vào track đang chọn. Trên macOS còn có **File › Import Cues…** ở thanh
menu; mục đó lúc nào cũng bấm được, nhưng không làm gì trong Show Mode hay khi đang mở một
hộp thoại. Cuebo tự nhận dấu
phân cách (phẩy, chấm phẩy hay tab: dấu có mặt trên nhiều dòng đầu nhất, nên một dòng tiêu
đề không làm lẫn) và đọc được file UTF-8, có hoặc không có BOM, và file UTF-16 có BOM. Chữ ở
bảng mã khác được đọc như Latin-1, và hộp thoại cảnh báo chữ có dấu có thể sai; hãy lưu lại
file dạng "CSV UTF-8" trong bảng tính rồi nhập. File lớn hơn 8 MB hoặc quá 50.000 dòng, hay
không phải chữ, bị từ chối và hộp thoại nói lý do; không có gì thay đổi. Khi chưa chọn track
nào thì hộp thoại không mở, và một thông báo nói *Chọn một track để nhập cue vào.*

Hộp thoại hiện tám dòng đầu, và chỉ dùng tối đa 64 cột đầu của file rộng hơn (có báo). Phía
trên mỗi cột, chọn cột đó chứa gì: **TIME**, **CUE** (số cue), **LOẠI CUE**, **NHÃN**,
**FADE**, **GHI CHÚ**, **OSC** hoặc **COMMAND**, hay *Không dùng*. Mỗi trường nằm trên một
cột. Cuebo đoán cột theo dòng đầu khi tên là `time`, `timecode`, `tc` hoặc `start`; `label`,
`name`, `cue name` hoặc `description`; `cue`, `cue id`, `cue number`, `number` hoặc `no`;
`fade` hoặc `fade time`; `note`, `notes`, `info` hoặc `comment`; `type` hoặc `cue type`;
`osc` hoặc `osc message`; `command`. Không có các tên đó thì lấy cột đầu tiên đọc ra được là
thời gian, và khi không có dòng tiêu đề thì cột ngay sau nó là NHÃN. Ô **Dòng đầu là dòng tiêu đề** được tích khi dòng đầu trông như tiêu đề (dòng đầu
có thời gian thì không bao giờ là tiêu đề); bỏ tích nếu dòng đầu là một cue. Khoảng trắng
hai đầu ô bị bỏ.

- **TIME** là timecode (`01:00:02:00`), đã gồm offset của track, hoặc số giây tính từ
  đầu track (`2.5` hay `2,5`); chọn ở **Thời gian được viết dạng**. Timecode quay qua nửa
  đêm cùng offset được đọc theo cách đó.
- **Loại cue:** tên trong cột loại chọn loại, không phân biệt hoa thường. Tên dự án chưa
  có thì thành loại cue mới, tối đa 32 loại mỗi file, theo cùng luật như trong hộp loại
  cue. Ô trống, tên bị từ chối, hoặc file không có cột loại thì dùng **Loại cue khi file
  không nêu loại**, chỉ có thể là loại đang hiện trên track nhận cue, không khóa, và nằm trong
  solo nếu đang solo.
- **Cue** và **Fade** đọc như các ô của bảng cue; ô nào không đọc được thì trường đó để
  trống và cue vẫn được nhập.

Hộp thoại cho biết sẽ nhập bao nhiêu cue. Một dòng bị bỏ, và thông báo sau khi nhập đếm
chúng, khi thời gian không đọc được hoặc nằm ngoài track (trước offset, hoặc sau cuối
nhạc), khi loại của nó đang khóa, đang ẩn trên track nhận cue hay nằm ngoài solo, hoặc khi
đã có cue cùng loại ở khung đó, trên track hay ở dòng trước trong file. Dòng trống bị bỏ qua
mà không đếm. Cả lần nhập là một bước undo và các cue vừa nhập được chọn sẵn.

#### Timecode của grandMA3

File có tên đuôi `.xml` được đọc như một timecode do grandMA3 xuất ra
(`Export Timecode N "<file>"`, nằm trong `gma3_library/datapools/timecodes`). File do Cuebo
ghi cũng đọc được (xem [Xuất timecode cho grandMA3](#xuất-timecode-cho-grandma3)). Không có
cột nào để chọn, chỉ có **Loại cue khi file không nêu loại**, và các dòng bị bỏ cũng như với
một bảng.

- Mỗi event `Goto` của một sequence thành một cue, mang số cue của nó. Nhãn của cue là tên
  cue, khi grandMA3 ghi tên cue thay cho `Cue <số>`. Event `Go+` có cue đích cũng được nhập,
  và hộp thoại ghi chú rằng `Go+` chạy cue mà không assert cue đó.
- Bị bỏ và có đếm: event loại khác (*không phải Goto hay Go+*), và event không trỏ tới một cue
  của sequence (*không có cue đích*). Track có target không phải sequence, track không có cue,
  sub-track fader và marker bị bỏ mà không đếm. Track không có target vẫn được đọc: onPC bỏ
  target khi không tìm thấy sequence nhưng vẫn giữ các event.
- Khi có nhiều track chứa cue, chọn một track ở **Track grandMA3**. Track không có tên hiện là
  *Track 2*, v.v., theo vị trí trong file.
- Thời gian là chỗ của event trong time range, cộng chỗ bắt đầu của range, cộng offset của
  timecode. Đó là timecode bàn nhận, nên được đọc như timecode trong bảng, theo offset của
  track. Thời gian được làm tròn tới khung gần nhất của track nhận cue. grandMA3 chỉ dùng
  khung để hiển thị, nên frame rate của nó không được dùng.
  Trên track 29.97 drop-frame, thời gian rơi vào nhãn bị bỏ được dời sang nhãn kế tiếp.
  Event có thời gian, chỗ bắt đầu time range hay offset của timecode không đọc được thì tính là
  *thời gian không đọc được*.
- File do grandMA3 trước bản 2.0 tạo ra vẫn được đọc, kèm lời nhắc kiểm lại các cue.
- Đã thử với timecode do grandMA3 onPC 2.5.1.1 xuất ra.

#### Timecode của grandMA2

File `.xml` do grandMA2 xuất bằng `Export Timecode N "<file>"` (nằm trong thư mục
`importexport`) cũng đọc được, và file do Cuebo ghi cũng vậy (xem
[Xuất timecode cho grandMA2](#xuất-timecode-cho-grandma2)). Cũng như với grandMA3, chỉ có
**Loại cue khi file không nêu loại** để chọn.

- Mỗi event `Goto` thành một cue. grandMA2 đặt tên cue là `<tên> <số>`, hoặc `Cue <số>` khi cue
  không có tên, và Cuebo đọc số cue và nhãn từ đó.
- Bị bỏ và có đếm: event loại khác, như `Go` hay `Top` (*không phải Goto*), và event không có
  cue (*không có cue đích*). Event có thời gian, offset hay sequence không đọc được thì tính là
  *thời gian không đọc được*.
- Khi không đọc được số cue từ tên, hộp thoại báo có bao nhiêu event như vậy và lấy vị trí của
  cue trong sequence làm số. Khi đó **Chọn file sequence…** đọc một sequence do grandMA2 xuất
  (`Export Sequence N "<file>"`) và lấy số cùng tên cue từ đó. File đó chỉ dùng cho track đã
  chọn nó. Khi file không có cue nào mà các event trỏ tới, hộp thoại báo điều đó.
- Khi có nhiều track, trong một hay nhiều timecode, chọn một track ở **Track grandMA2**. Mỗi
  track hiện là *tên timecode: tên track*.
- Thời gian tính bằng phần ba mươi giây, dù timecode hiển thị theo frame format nào, cộng
  offset của timecode. Thời gian được làm tròn tới khung của track nhận cue.
- Đã thử với timecode do grandMA2 onPC 3.9.63.11 xuất ra.

### Xuất cue

**⋯ › Xuất cue…** trong menu dự án, hoặc Mod+Shift+E, ghi cue ra file CSV hoặc TAB, file
cho REAPER, ChamSys MagicQ, grandMA2 hoặc grandMA3, hay bảng cue để in, hoặc gửi sang ETC Eos (bên dưới). Trên macOS còn có **File › Export Cues…** ở thanh
menu; mục đó lúc nào cũng bấm được, nhưng không làm gì khi đang mở một hộp thoại. Hộp thoại
có ba phần: **loại cue** cần ghi, **track** (có **Chọn tất cả**) và **định dạng**. Lúc đầu
mọi track đều được tích, và mọi loại hiện trên ít nhất một track trong số đó cũng vậy. Loại
bị ẩn trên mọi track được tích, hoặc nằm ngoài solo, có trong danh sách nhưng chưa tích;
tích nó để ghi cue của nó. Loại đã khóa được tích như các loại khác: xuất chỉ đọc. Nút
**Xuất** tắt khi không còn gì để ghi, và hộp thoại cho biết sẽ ghi bao nhiêu cue vào bao
nhiêu file. Dự án chưa có cue nào thì hộp thoại không mở, và một thông báo nói *Dự án chưa
có cue nào để xuất.*

- **Cột:** `Track`, `Time`, `Cue`, `Type`, `Label`, `Fade`, `Note`, `OSC`, `COMMAND`, dòng
  tiêu đề luôn bằng tiếng Anh dù giao diện dùng tiếng nào. Cue sao chép lên clipboard chỉ có
  bảy cột đầu. Time là timecode đã cộng offset của track, như
  trong bảng cue. Fade viết như trong bảng cue (`2`, `1/2` hoặc `+`). Các dòng xếp theo thứ
  tự track, rồi theo thời gian. Ô được ghi nguyên như đã gõ: nhãn như `+1` hay `-3 dB` giữ
  nguyên, nên bảng tính có thể tưởng là công thức, nhưng nhập file đó lại thì ra đúng các
  cue cũ.
- **CSV** là UTF-8 có BOM để Excel đọc đúng chữ có dấu; ô có dấu phẩy, dấu nháy kép hay
  xuống dòng được đặt trong dấu nháy. **TAB** là UTF-8 không có BOM; tab hoặc xuống dòng
  trong ô được đổi thành một dấu cách, và ô có dấu nháy kép được đặt trong dấu nháy với mỗi
  dấu nháy gấp đôi.
- **Một file** đặt tên theo dự án (`Show.csv` hoặc `Show.tsv`) và hộp thoại lưu của hệ
  thống hỏi trước khi ghi đè. Tên gõ vào mà không có đuôi (`.csv`; `.tsv`, `.tab` hoặc `.txt`
  với TAB) được thêm `.csv` hoặc `.tsv`, và khi đó chính Cuebo hỏi trước khi thay file trùng
  tên. Tích **Mỗi track một file** để chọn một thư mục: mỗi file là
  `Show - 01 Tên track.csv`, số theo vị trí của track trong dự án, và track không có cue
  nào để ghi thì không có file. File đã có sẵn trong thư mục được nêu tên trong một câu hỏi
  và chỉ bị thay nếu bạn đồng ý; những file khác giữ nguyên và các file đã ghi vẫn còn. Ký
  tự mà tên file không chứa được bị đổi thành `_`.
- Nếu một file không ghi được, hộp thoại vẫn mở và nói file nào, vì sao, và đã ghi được bao
  nhiêu file trước đó.

Xuất không đổi dự án: không là một bước undo và không đánh dấu dự án đã đổi. File CSV hoặc
TAB làm ở đây đọc lại được bằng **Nhập cue…**.

### Xuất marker cho Reaper

Trong hộp thoại **Xuất cue**, định dạng **Marker cho Reaper (CSV)** ghi các cue thành một danh
sách marker mà Reaper đọc được. Loại cue, track và **Mỗi track một file** hoạt động như
với file CSV.

- Mỗi cue thành một marker. Tên marker là số cue rồi nhãn (`12 Intro`), chỉ một trong hai nếu
  cái kia trống. Marker được đánh số `M1`, `M2`, … theo thời gian trong mỗi file. Một file
  cho nhiều track thì marker của các track nằm chung một danh sách, xếp theo thời gian tính
  từ đầu track của chính nó, nên marker của các track xen lẫn nhau; với Reaper, hãy tích
  **Mỗi track một file**.
- Thời gian của marker tính từ mẫu đầu tiên của nhạc trên track. **Offset** và **Pre-roll**
  của track không được cộng vào. Vì vậy trong Reaper, hãy đặt file nhạc ở đầu project (vị trí
  0), và các marker rơi đúng vào những chỗ ấy trong nhạc.
- Tên file kết thúc bằng ` - Reaper.csv` (`Show - Reaper.csv`), để không đè file CSV cùng tên.
  File được ghi không có byte order mark.
- Các cột là `#`, `Name`, `Start`, `End` và `Length`. `Start` viết dạng `m:ss.mmm` (số phút
  có thể quá 59); `End` và `Length` để trống, đúng như một marker.

Để đưa marker vào Reaper, mở **View > Region/Marker Manager** và dùng **Import** (gộp với các
marker đang có, hoặc thay chúng), hoặc kéo file `.csv` vào cửa sổ đó.

Bố cục file được suy từ User Guide của Reaper (v7.86); chưa thử trên chính Reaper. File này
không đọc lại được bằng **Nhập cue…**.

### Xuất cue cho ChamSys MagicQ

Trong hộp thoại **Xuất cue**, định dạng **ChamSys MagicQ (CSV)** ghi các cue thành một file mà
MagicQ đọc như bảng giờ của cue. Loại cue, track và **Mỗi track một file** hoạt động như với
file CSV.

Để đưa vào MagicQ, trước hết chọn đúng playback sẽ nhận cue, rồi mở **Cue Stack › View TC ›
Import TC Timings**, chọn file, và dùng **Make Cues**. Ở đó MagicQ còn có **Make TC Stack** và
**Load Markers**; file của Cuebo mới chỉ được thử với **Make Cues**, trên MagicQ 1.9.8.3. Đặt
**Timecode Frame Type** khớp frame rate của track:

| Track | Frame Type |
|---|---|
| 24 fps | Film 24 |
| 25 fps | EBU 25 |
| 30 fps | SMPTE30 |
| 29,97 drop-frame | NTSC30 (chưa thử) |

Cho tới nay mới thử được EBU 25 (các loại khác bị khóa trong Demo Mode của MagicQ).

- Mỗi cue là một dòng: `hh:mm:ss.cc`, tên, comment, và ô cuối để trống. Dòng đầu là dòng
  tiêu đề, MagicQ luôn bỏ qua.
- Giờ là timecode mà MagicQ sẽ nhận từ Cuebo: vị trí của cue cộng **Offset** của track, như
  cột TIME của bảng cue. Hai chữ số cuối là phần trăm giây (một khung ở 25 fps là `.04`, nên
  khung 12 là `.48`). MagicQ không đọc được khung, và đọc `.500` thành thêm năm giây.
- Tên là số cue rồi nhãn (`12 Intro`), cắt ở 15 byte, là tất cả những gì MagicQ giữ; chỗ cắt
  nằm giữa các chữ, nên một chữ có dấu không bị chẻ đôi. MagicQ tự đánh số cue 1, 2, 3, nên
  số cue nằm trong tên.
- Comment là tên đầy đủ, rồi ` / ` và ghi chú của cue, tối đa 159 byte.
- Dấu ngoặc kép `"` được ghi thành `'` và xuống dòng thành dấu cách, vì MagicQ sẽ đổi chúng
  thành thứ khác.
- Các dòng theo thứ tự giờ. MagicQ đánh dấu `*` cho giờ đi lùi.
- Đừng để show vắt qua 24:00:00. Nếu Offset của track làm các cue đi qua nửa đêm, giờ quay về
  `00:00:00` và các cue sau chỗ quay đứng trước trong file, nên thứ tự trong stack ngược với
  thứ tự chạy. Hãy chọn Offset để cả show nằm trong một ngày.
- Tên file kết thúc bằng ` - MagicQ.csv`. File là UTF-8, không có byte order mark.
- Mỗi lần nhập thêm cue vào cuối Cue Stack của playback đang chọn. Muốn các stack riêng, xuất
  một file cho mỗi loại cue (bỏ tích các loại khác) và nhập vào từng playback. File làm cho
  Reaper không dùng được cho MagicQ.

### Xuất timecode cho grandMA3

Trong hộp thoại **Xuất cue**, định dạng **grandMA3 (timecode XML)** ghi một file timecode cho mỗi
track có cue: track 1 vào Sequence 1 và Timecode 1, track 2 vào Sequence 2 và Timecode 2, cứ
thế. Mỗi cue thành một lệnh `Goto` tới số cue của nó trong sequence đó, ở giờ mà bàn nhận,
tính từ **Offset** của track. Cue không có số mà bàn nhận được (tối đa ba số lẻ) được số nguyên
kế sau số lớn nhất trên track. Cue không có số mà bị dời giờ sẽ làm đổi các số tự động sau nó,
nên hãy đặt số riêng cho cue trước khi ghi chúng vào bàn. Chỉ ghi timecode, không bao giờ ghi
sequence.

1. Ghi các cue vào Sequence L (L là vị trí của track trong dự án), cùng số. Cue chưa có lúc
   nhập sẽ mất liên kết, và ghi cue đó sau cũng không nối lại được.
2. Chép file vào `gma3_library/datapools/timecodes`.
3. Chạy `Import Timecode L "<file>"`.

- Tên file là `Show - Tên track - grandMA3 TC1.xml`. File là UTF-8 có byte order mark.
- Frame rate hiện ra là của track; track 29.97 drop-frame hiện 30 fps, với giờ lấy theo nhãn
  timecode.
- Cách ghi file đã được thử trên grandMA3 onPC 2.5.1.1. Giờ quá một tiếng chưa được thử.

### Xuất timecode cho grandMA2

Trong hộp thoại **Xuất cue**, định dạng **grandMA2 (timecode XML)** ghi hai file cho mỗi track
có cue: một sequence và một timecode. Track L vào Sequence L ở executor 1.L, và vào Timecode L.
grandMA2 trỏ event tới cue theo vị trí của cue trong sequence, không theo số cue. Vì vậy file
sequence có đúng các số cue của lần xuất, theo thứ tự, lấy nhãn cue làm tên. Số cue tính như
với grandMA3.

1. Chép cả hai file vào thư mục `importexport`. Trên onPC, thư mục đó là
   `C:\ProgramData\MA Lighting Technologies\grandma\gma2_V_<phiên bản>\importexport`.
2. Chạy `Import "<file sequence>" At Sequence L /nc` vào một sequence trống, ghi tên file
   nhưng bỏ `.xml`. Các cue tạo ra chưa có giá trị nào: hãy ghi vào chúng sau. Dùng sequence
   của bạn cũng được, nếu nó có đúng các số cue này theo thứ tự này.
3. Chạy `Assign Sequence L At Executor 1.L`.
4. Chạy `Import "<file timecode>" At Timecode L /nc`.

- Thời gian tính bằng phần ba mươi giây, từ **Offset** của track; offset đó thành offset của
  timecode. Frame format hiện ra theo frame rate của track. Track 29.97 drop-frame hiện 30 FPS,
  với giờ lấy theo nhãn timecode.
- Tên file là `Show - Tên track - grandMA2 TC1.xml` và `Show - Tên track - grandMA2 Seq1.xml`.
- Đã thử trên grandMA2 onPC 3.9.63.11. Cả hai file đều nhập được. Khi phát timecode bằng đồng
  hồ của chính onPC, đúng cue chạy đúng giờ. Chưa thử với timecode từ nguồn ngoài, vì onPC
  không nhận được nếu thiếu phần cứng MA. Cách offset được áp dụng là đọc từ cửa sổ timecode
  của onPC.

### In bảng cue

Trong hộp thoại **Xuất cue**, định dạng **Bảng in (HTML)** ghi một trang web chứa các cue đã
chọn. Mở trang đó bằng trình duyệt web, rồi dùng lệnh In của trình duyệt để in hoặc lưu
thành PDF. Cuebo không tự ghi PDF.

- Trang ghi tên dự án và ngày giờ xuất. Mỗi track có một phần riêng, kèm frame rate và
  offset, và khi in thì bắt đầu ở trang mới.
- Các cột: TIME (đã cộng offset của track, như trong bảng cue), CUE, LOẠI CUE (kèm một ô vuông
  nhỏ màu của loại), NHÃN, FADE và GHI CHÚ. Ghi chú có xuống dòng thì giữ nguyên. Tên cột theo
  ngôn ngữ của Cuebo. Các dòng xếp theo thời gian.
- Trang đặt sẵn khổ A4 dọc, chữ đen trên nền trắng. Tên cột lặp lại ở mỗi trang in, và một
  dòng không bao giờ bị cắt ngang hai trang.
- Tên file là `Show - cue sheet.html`. Khi tích **Mỗi track một file**, mỗi file là
  `Show - 01 Tên track - cue sheet.html`. Trang không tải gì từ mạng.

### Gửi cue sang ETC Eos

Trong hộp thoại **Xuất cue**, định dạng **ETC Eos (gửi qua mạng)** không ghi file mà gửi cue
qua mạng tới bàn Eos đang chạy. Gõ **Địa chỉ** của bàn (tên máy hoặc địa chỉ IP); **Cổng** là
3037, cổng TCP mà Eos luôn nghe. Cả hai được nhớ lại. Nút **Gửi** tắt khi chưa có địa chỉ.

- Bàn phải ở chế độ Live. Nếu bàn vẫn ở Blind, hộp thoại báo: tắt Blind rồi gửi lại.
- Chỉ gửi event: mỗi track một event list (track 1 vào list 1, chạy cue list 1), mỗi cue một
  event ở giờ mà bàn nhận. Cue không bao giờ được ghi: hãy ghi cue trên bàn, hoặc event sẽ nối
  theo số khi cue có trên bàn. Số cue tính như với grandMA3. Gửi lại một list thì list cũ được
  thay.
- Liên kết từ mỗi cue list tới event list của nó (Execute Timecode) chỉ được đặt nếu cue list đã
  có khi gửi. Gửi trước khi ghi cue thì event tới mà không có liên kết này: hãy gửi lại khi cue
  đã có trên bàn.
- Event list được tạo cho timecode SMPTE (LTC), Source 1, bật External. Muốn chạy bằng MIDI
  timecode (MTC), đổi Type của list thành MIDI trên bàn. ETCnomad chỉ đọc MTC từ cổng ảo như
  loopMIDI khi bật Setup > Device > Show Control > USB MIDI/SMPTE.
- Event list của Eos chạy 24, 25 hoặc 30 fps, nên track 29.97 drop-frame được gửi ở 30. Hộp
  thoại báo điều này trước khi gửi, và cả khi một track có hai cue cùng số.
- Khi bàn trả lời mọi lệnh mà không có lỗi, hộp thoại đóng và một thông báo hiện *Đã gửi n
  lệnh tới …*. Nếu không, hộp thoại vẫn mở: nó hiện các lỗi bàn trả về, tối đa năm lỗi, hoặc
  báo rằng chưa đọc được hết câu trả lời.

### Xuất file âm thanh có LTC

Menu **⋯** phía trên danh sách track có ba mục ghi track đang chọn thành file WAV có timecode:

| Mục menu | File chứa gì |
|---|---|
| **Xuất file âm thanh: chỉ LTC…** | Một kênh: LTC. |
| **Xuất file âm thanh: LTC bên trái…** | Hai kênh: LTC ở bên trái, nhạc gộp mono ở bên phải. |
| **Xuất file âm thanh: LTC bên phải…** | Hai kênh: nhạc gộp mono ở bên trái, LTC ở bên phải. |

Mỗi mục hỏi nơi lưu và gợi ý tên `<tên track> LTC.wav`, `<tên track> LTC left.wav` hoặc
`<tên track> LTC right.wav`. Trong lúc ghi có một hộp với thanh tiến độ và nút **Hủy**. Các
mục bị tắt, kèm một dòng nói lý do, khi track đang chọn không có nhạc để Cuebo phát.

- File là WAV 24 bit, tần số lấy mẫu của chính file nhạc của track. Không lấy mẫu lại. File
  nhạc mono giữ nguyên; file stereo được gộp mono theo (trái + phải) / 2.
- File chỉ có nhạc của khe chính, không có Media 2 hay Media 3. Kênh LTC của file nhạc (xem
  [File có LTC ghi sẵn](#file-có-ltc-ghi-sẵn)) bị bỏ ra khỏi phần nhạc.
- File sẽ vượt 4 GB thì bị từ chối.
- File bắt đầu ở đầu pre-roll của track, nên khung LTC đầu tiên là offset của track trừ
  pre-roll (quấn lại sau 24 giờ), và kết thúc ở mẫu cuối của nhạc. Trong pre-roll nhạc im
  trong khi LTC chạy.
- Mức LTC lấy từ **Cài đặt > Timecode**, và **Tắt LTC** không áp vào: LTC đang tắt thì file
  vẫn có LTC ở mức đó. Nhạc giữ mức gốc của file: âm lượng **OUT**, thanh
  *Âm lượng file chính* của track và âm lượng của Media 2, Media 3 đều không áp vào file
  xuất. LTC giống từng mẫu với LTC mà Cuebo phát cho track đó ở cùng tần số lấy mẫu.
- **Hủy**, hay một lỗi như đĩa đầy hoặc thư mục không ghi được, không để lại file nào, kể cả
  file ghi dở. Mỗi lúc chỉ chạy một lần xuất.
- Xuất không đổi dự án, và chạy được trong [Show Mode](#show-mode) lẫn khi nhạc đang phát;
  nhạc vẫn phát tiếp.

Dùng file này khi có thứ khác phải chạy cùng timecode: trong phần mềm dựng, hoặc trên máy
phát khác, với LTC đi tới bàn điều khiển ánh sáng.

## Sao lưu

Cuebo thỉnh thoảng chép dự án đang mở vào một thư mục sao lưu, để sự cố hay một thao tác
nhầm chỉ làm mất vài phút chứ không mất cả chương trình.

- **Khi nào:** mỗi 5 phút (**Cài đặt > Sao lưu**, từ 1 đến 120), khi dự án có thay đổi chưa
  lưu mà bản sao lưu gần nhất chưa có. Dự án đã lưu và không đổi thì không được sao lưu,
  ở màn hình bắt đầu không ghi gì, và dự án chưa đổi từ lần sao lưu trước thì không ghi
  lại. Bản sao lưu vừa mở được coi là đã sao lưu cho tới khi bạn sửa nó. Sao lưu không lưu dự án, không đánh dấu dự án đã lưu và không thêm bước undo.
- **Ở đâu:** thư mục `Backups` trong thư mục dữ liệu của Cuebo (`%APPDATA%\io.github.nautiam.cuebo\`
  trên Windows, `~/Library/Application Support/io.github.nautiam.cuebo/` trên macOS,
  `~/.local/share/io.github.nautiam.cuebo/` trên Linux), hoặc thư mục bạn chọn trong Cài
  đặt; thư mục đang dùng hiện ở đó. Mỗi bản sao lưu là một file dự án tên
  `<dự án> 1a2b3c4d 2026-12-15 21.30.05.cuebo`: tám chữ và số lấy từ chỗ đặt file dự án,
  rồi ngày giờ địa phương. Bản sao lưu ghi gọn hơn một dự án đã lưu nhưng mở như mọi dự án.
  Dự án chưa đặt tên dùng
  tên *Chưa đặt tên* (*Untitled* khi giao diện bằng tiếng Anh), không có tám chữ và số đó. Tên dự án mà tên file không chứa được thì được sửa trong tên bản sao lưu:
  `/ \ : * ? " < > |` và ký tự điều khiển thành `_`, dấu cách và dấu chấm ở hai đầu bị bỏ,
  tên bị cắt còn 80 ký tự, và tên thiết bị của Windows như `CON` được thêm `_` đằng trước.
- **Giữ bao nhiêu:** 20 bản mới nhất cho mỗi dự án (từ 1 đến 200 trong Cài đặt). Bản cũ
  hơn bị xóa. Chỉ file có đúng tên đó kèm ngày giờ mới bị xóa; file khác trong thư mục để
  nguyên. Bản sao lưu của dự án khác được đếm riêng, kể cả dự án cùng tên file ở thư mục
  khác. Bản sao mở từ một bản sao lưu có bộ riêng, với tám chữ và số lấy từ file sao lưu đó;
  mọi dự án chưa đặt tên được đếm chung. Bản sao lưu của dự án đã có file, đặt tên từ
  trước khi Cuebo thêm tám chữ và số đó, thì không bao giờ bị xóa.
- **Sao lưu ngay** trong Cài đặt > Sao lưu ghi một bản ngay, kể cả khi tự sao lưu đang tắt
  hoặc chưa có gì đổi, và cho biết bản ghi ở đâu hoặc vì sao không ghi được. Nút này tắt ở
  màn hình bắt đầu, khi chưa mở dự án nào, và trong lúc bản sao lưu nó vừa bắt đầu đang được
  ghi. **Sao lưu mỗi (phút)** và **Số bản sao lưu giữ cho mỗi dự án** tắt khi **Tự sao lưu**
  tắt.
- **Nếu không ghi được bản sao lưu** (thư mục đầy, chỉ đọc hay không còn), một thông báo ở trên cùng nói một lần. Nó chỉ hiện
  lại sau khi đã có một lần sao lưu thành công.
- **Khôi phục:** chọn **Mở…** rồi chọn file sao lưu. Nó mở như một bản chưa lưu, tiêu đề
  là tên dự án kèm dấu chấm, và không vào danh sách gần đây. **Lưu** hỏi nơi lưu và gợi ý
  `<dự án>.cuebo`, nên không bao giờ lưu đè lên bản sao lưu. Điều này chỉ đúng với file nằm
  trong thư mục sao lưu đang dùng. Bản sao lưu đã chép hay chuyển sang chỗ khác, hoặc còn
  nằm trong thư mục cũ sau khi bấm **Đổi thư mục…** hay **Dùng thư mục mặc định**, thì mở như
  một dự án thường: nó giữ chỗ của nó, vào danh sách gần đây, và **Lưu** ghi đè lên nó.

## Undo và redo

Mọi thay đổi của dự án đều undo được: thêm, xóa, đổi tên, sắp xếp track, và mọi trường
trong hộp thoại track. Ctrl/Cmd+Z để undo; Ctrl/Cmd+Shift+Z để redo (trên Windows và
Linux dùng Ctrl+Y cũng được). Cuebo giữ 200 bước gần nhất. Thả nhiều file một lúc được
tính là một bước.

Lịch sử undo thuộc về dự án đang mở và mất khi bạn đóng dự án.

## Cài đặt

Nút bánh răng ở đầu bên trái thanh dưới cùng (hoặc Ctrl/Cmd+,) mở Cài đặt.

- **Cue:**
  - **Đặt nhãn khi tạo cue** và **Khi đặt nhãn** (**Phát tiếp** hoặc **Tạm dừng**): cũng là
    hai cài đặt của Ctrl+Shift+L và Ctrl+Shift+P (Cmd+Option+L và Cmd+Option+P trên Mac).
  - **Fade mặc định (giây)**: fade của cue mới, từ 0 tới 3600 giây; để trống là không có.
    Giá trị được lưu khi nhấn Enter hoặc rời ô; giá trị Cuebo không nhận thì ô trở về giá
    trị đã lưu.
  - **Đếm tới cue kế và từ cue trước**: phần đếm dưới đồng hồ và dải cue kế.
  - **Quay về điểm bắt đầu khi dừng**: giống nút trên thanh phát và phím `R`.
  - **Tự cuộn bảng cue** khi đang phát, và **Kim phát đi theo cue đang kéo**.
  - **Chiều cao dòng** của bảng cue: Nhỏ, Vừa hoặc Lớn.
  - **Cột**: tích CUE, FADE, GHI CHÚ, TRIGGER và TRIGDELAY, OSC và COMMAND để hiện (ba mục
    sau cùng lúc đầu tắt), và dùng mũi tên để xếp thứ tự. **Đặt lại thứ tự** trả thứ tự về
    như cũ mà giữ các ô đã tích; **Đặt lại độ rộng** trả độ rộng bạn đã kéo về như cũ.
  - **Đặt lại mặc định** trả mọi cài đặt trong trang này về như cũ.
- **Track:** **Frame rate mặc định** và **Pre-roll mặc định (giây)** cho track mới,
  **Cách đánh số track** (Số và tên, Chỉ số, Chỉ tên), **Về đầu track khi đổi track** và
  **Khi hết track** (Dừng, Phát track kế, Chuyển sang track kế rồi chờ; xem
  [Khi hết track](#khi-hết-track)). **Đặt lại mặc định** trả về 30 fps, không pre-roll, số và
  tên, về đầu track, và Dừng.
- **Phím tắt:** phím của nhóm phát và cue và ba cỡ bước; xem [Đổi phím](#đổi-phím).
  **Đặt lại mặc định** trả mọi phím và cỡ bước về như cũ.
- **Sao lưu:** **Tự sao lưu**, **Sao lưu mỗi (phút)**, **Số bản sao lưu giữ cho mỗi dự án**,
  thư mục sao lưu (**Đổi thư mục…**, **Dùng thư mục mặc định**) và **Sao lưu ngay**; xem
  [Sao lưu](#sao-lưu). **Đặt lại mặc định** trả về tự sao lưu mỗi 5 phút, giữ 20 bản, thư
  mục mặc định.
- **Đầu ra âm thanh:** thiết bị và việc mỗi kênh của nó phát gì, khe 2 và khe 3, và **Track
  dài** (**Giới hạn cache (GB)**, **Xóa cache**); xem [Đầu ra âm thanh](#đầu-ra-âm-thanh),
  [Ba khe thiết bị](#ba-khe-thiết-bị) và [Track dài](#track-dài).
- **Timecode:** **Timecode vào** (xem
  [Chạy theo timecode từ máy khác](#chạy-theo-timecode-từ-máy-khác)) và LTC, MTC, Art-Net
  ra; xem [Timecode](#timecode).
- **OSC:** gửi thông điệp của cue, thông điệp trạng thái, và nghe lệnh; xem
  [Cài đặt > OSC](#cài-đặt--osc).
- **Video:** Notes Overlay và những gì cửa sổ video hiện; xem [Notes Overlay](#notes-overlay).
- **Ngôn ngữ:** **Theo hệ điều hành**, **English** hoặc **Tiếng Việt**. Đổi là có tác
  dụng ngay. **Đặt lại mặc định** ở mục này trả về **Theo hệ điều hành**.

Cài đặt được lưu ngay khi bạn đổi và dùng chung cho mọi dự án.

## Phím tắt

*Mod* là Cmd trên Mac, là Ctrl trên Windows và Linux. Windows và Linux có cùng một bộ phím;
bảng ghi mỗi phím trên hai hệ đó và trên Mac.

Trên bàn phím của hệ chữ khác, như tiếng Nga, tiếng Hy Lạp hay tiếng Do Thái, hầu hết phím gõ
ra chữ hay số của hệ chữ đó, kể cả phím dấu câu, chạy như ký tự ở cùng chỗ trên bàn phím Mỹ:
trên bàn phím tiếng Nga, Ctrl+ы là lưu, Ctrl+б mở Cài đặt (Ctrl+, trên bàn phím Mỹ), và phím
bấm trong **Cài đặt > Phím tắt** được giữ là ký tự Mỹ đó. Bố cục Latin như AZERTY của Pháp hay
Dvorak thì theo chữ in trên phím, trừ khi giữ Alt (Option trên Mac): Option đổi ký tự phím gõ
ra, nên khi giữ Alt hay Option, phím chữ hay số được đọc theo chỗ của nó trên bàn phím Mỹ. Trên
Dvorak, Cmd+Option+L trên Mac là phím ở chỗ chữ L của bàn phím Mỹ.

Đây là các phím Cuebo có lúc đầu; [Đổi phím](#đổi-phím) nói phím nào đổi được.

| Windows và Linux | macOS | Tác dụng |
|---|---|---|
| Space | Space | Phát hoặc tạm dừng |
| ← / → | ← / → | Dời kim phát một khung (trong bảng cue: sang ô bên cạnh) |
| Shift+← / Shift+→ | Shift+← / Shift+→ | Dời kim phát mười khung |
| Ctrl+← / Ctrl+→ | Cmd+← / Cmd+→ | Dời kim phát năm giây |
| `,` | `,` | Về đầu track |
| `.` | `.` | Về cuối track |
| `[` / `]` | `[` / `]` | Đặt đầu (A) / cuối (B) của vòng lặp A–B tại kim phát |
| `\` | `\` | Bật hoặc tắt vòng lặp A–B |
| `<` / `>` | `<` / `>` | Track trước / track sau |
| `R` | `R` | Bật hoặc tắt quay về điểm bắt đầu khi dừng |
| Ctrl+N | Cmd+N | Track mới |
| Ctrl+E | Cmd+E | Sửa track đang chọn |
| Ctrl+O | Cmd+O | Mở dự án |
| Ctrl+S | Cmd+S | Lưu |
| Ctrl+Shift+S | Cmd+Shift+S | Lưu thành |
| Ctrl+, | Cmd+, | Cài đặt |
| Ctrl+Shift+, | Cmd+Shift+, | Cài đặt, mở ở mục Đầu ra âm thanh |
| Ctrl+Z | Cmd+Z | Undo |
| Ctrl+Shift+Z hoặc Ctrl+Y | Cmd+Shift+Z | Redo |
| 1 … 9, 0 | 1 … 9, 0 | Thả cue của mười loại đang hiện đầu tiên tại kim phát |
| ↑ / ↓ | ↑ / ↓ | Tới cue trước / cue sau và chọn nó (trong bảng cue: chỉ chọn, kim phát đứng yên) |
| `S` | `S` | Đưa các cue đang chọn về kim phát, giữ nguyên khoảng cách |
| `L` / `F` | `L` / `F` | Gõ nhãn / fade của cue đang chọn, hoặc của cue tại kim phát |
| Delete hoặc Backspace | Delete hoặc Backspace | Xóa các cue đang chọn |
| Ctrl+A | Cmd+A | Chọn mọi cue trong bảng (khi đang tìm: các cue đang hiện) |
| Alt+← / Alt+→ | Option+← / Option+→ | Dời các cue đang chọn cùng kim phát một khung |
| Alt+Shift+← / Alt+Shift+→ | Option+Shift+← / Option+Shift+→ | Dời các cue đang chọn cùng kim phát mười khung |
| Ctrl+Shift+← / Ctrl+Shift+→ | Cmd+Option+← / Cmd+Option+→ | Dời các cue đang chọn cùng kim phát năm giây |
| Ctrl+X / Ctrl+C / Ctrl+V | Cmd+X / Cmd+C / Cmd+V | Cắt / sao chép / dán cue |
| Ctrl+G | Cmd+G | Tới cue |
| Ctrl+F | Cmd+F | Tìm cue trong bảng cue |
| Ctrl+Shift+I | Cmd+Shift+I | Nhập cue từ file CSV, TAB hoặc timecode grandMA2, grandMA3 |
| Ctrl+Shift+E | Cmd+Shift+E | Xuất cue (CSV, TAB, Reaper, MagicQ, grandMA2, grandMA3, bảng in hoặc Eos) |
| Ctrl+T | Cmd+T | Bật hoặc tắt Timeline Breakdown |
| | | Bật hoặc tắt Show Mode (lúc đầu chưa có phím; [tự gán](#đổi-phím)) |
| | | Mở hoặc đóng cửa sổ video (lúc đầu chưa có phím; [tự gán](#đổi-phím)) |
| Ctrl+L | Cmd+L | Bật hoặc tắt [Media Line-Up](#media-line-up) |
| Ctrl+Shift+L | Cmd+Option+L | Bật hoặc tắt đặt nhãn khi tạo cue |
| Ctrl+Shift+P | Cmd+Option+P | Bật hoặc tắt tạm dừng khi gõ vào cue |
| F hoặc Shift+F, Esc | F hoặc Shift+F, Esc | Trong cửa sổ video: bật hoặc tắt toàn màn hình, và thoát toàn màn hình |
| | Cmd+Q, Cmd+H, Cmd+Option+H, Cmd+M, Cmd+W | Thanh menu macOS: Quit Cuebo, Hide, Hide Others, Minimize, Close Window; menu **View** còn có mục toàn màn hình của hệ thống, với phím của nó |

Cần biết:

- Phím tắt nghỉ khi có hộp thoại đang mở.
- Trong một hộp thoại, Enter bấm nút chính của nó: **Thêm track** hay **Xong** ở hộp track,
  **Lưu** khi Cuebo hỏi lưu thay đổi, **Xuất**, **Nhập**, **Xong** ở Cài đặt, **Xong** ở Loại
  cue. Enter không bấm nút chính khi bàn phím đang ở một nút khác (Enter bấm nút đó, như
  trước), khi đang ở ô nhiều dòng, khi một danh sách đang mở, hay khi nút chính đang tắt.
  Enter không bao giờ bấm nút xóa, như **Xóa track**: hộp hỏi chỉ có nút xóa thì giữ như cũ.
  Trong một ô của Cài đặt, Enter áp dụng ô đó và để Cài đặt mở.
- Trong bảng cue, mũi tên trơn, Home, End, Enter và F2 dùng để đi giữa các ô và sửa ô (xem
  [Dùng bảng cue bằng bàn phím](#bảng-cue)).
- Khi bàn phím đang ở một thanh trượt (âm lượng **OUT**, mức LTC, âm lượng Media 2 hay Media
  3, *Âm lượng file chính*), mũi tên trơn, Home, End, Page Up và Page Down dời thanh đó chứ
  không dời kim phát; kèm Shift, Mod hay Alt thì vẫn là phím tắt. Thanh vị trí là ngoại lệ:
  phím của nó dời kim phát.
- Một menu (các nút **⋯**, nút cờ lê, nút cửa sổ) mở bằng Enter, Space hay ↓, còn ↑ mở nó ở mục
  cuối. Trong menu, ↑ và ↓ đi vòng qua các mục, Home và End tới mục đầu và mục cuối, Esc đóng
  menu và đưa bàn phím về nút mở.
- Trong Cài đặt, danh sách các mục là một điểm dừng Tab: ↑, ↓, Home và End đổi mục.
- Mở xong một dự án, hay bắt đầu dự án mới, thì bàn phím nằm ở **Track mới**.
- Khi bạn đang gõ trong một ô chữ, phím thường, Delete và Alt+mũi tên là để gõ, còn undo,
  redo, Mod+A, cắt, sao chép, dán, Mod+mũi tên và Ctrl+Shift+mũi tên (Cmd+Option+mũi tên
  trên Mac) thuộc về ô chữ.
- F5 và Ctrl/Cmd+R không làm gì, và chuột phải chỉ hiện menu trong ô chữ. Nếu không
  chặn, cả hai sẽ nạp lại cửa sổ và làm mất dự án chưa lưu.

### Đổi phím

**Cài đặt > Phím tắt** liệt kê phím của nhóm phát và cue. Bấm vào một phím, nhấn phím mới, và
nó có tác dụng ngay. **Delete** hoặc **Backspace** khi phím đang chờ (hoặc dấu **×** bên
cạnh) gỡ phím và để hành động không có phím; **Escape**, hay bấm ra chỗ khác, thôi chờ và
không đổi gì.

- **Đổi được gì:** Phát / Tạm dừng, hai phím di chuyển, cue trước và cue kế, về đầu, về cuối,
  A, B và bật tắt của vòng lặp, track trước và track sau, quay về điểm bắt đầu khi dừng, bật
  hoặc tắt Show Mode và mở hoặc đóng cửa sổ video (cả hai lúc đầu chưa có phím), bật hoặc tắt
  Media Line-Up, tìm cue, đưa cue về kim phát, nhãn, fade, và mười phím thả cue của mười
  loại đầu. Mỗi ô nhận một phím, kèm Shift cũng được, nhưng không nhận tổ hợp với Ctrl, Cmd
  hay Alt. Riêng Media Line-Up và tìm cue thì ngược lại: mỗi ô nhận Ctrl (Cmd trên Mac)
  kèm một chữ cái, và chỉ nhận như vậy, trừ Q, H, M và W, là các phím macOS dùng để thoát,
  ẩn, thu nhỏ và đóng cửa sổ, và trừ chữ đã thuộc một phím tắt cố định: N, O, S, Z, A, G, T,
  E, C, X, V và Y (Y vì Ctrl+Y là redo trên Windows và Linux; trên Mac Y cũng bị từ chối).
  Cuebo nói lý do, như *Ctrl+S đã là Lưu, nên không dùng …
  cho Bật hoặc tắt Media Line-Up được.*
- **Hai phím di chuyển kéo theo các phím còn lại.** Phím bạn gán cho *Lùi kim phát* là bước
  nhỏ, thêm Shift là bước vừa, thêm Ctrl hoặc Cmd là bước lớn, còn Alt, Alt+Shift và
  Ctrl+Shift (Cmd+Option trên Mac) là ba bước đó nhưng dời luôn các cue đang chọn. Vì thế
  hai ô này chỉ nhận chữ cái hoặc phím có tên như Home, không kèm Shift, không phải chữ số
  hay dấu câu, và một phím mà làm một trong các phím đó thành phím tắt không đổi được thì bị
  từ chối: `S` sẽ thành Ctrl hoặc Cmd+S là lưu, `Z` thành Ctrl hoặc Cmd+Z là undo, và trên
  Windows và Linux `I` thành Ctrl+Shift+I là nhập cue. Thông báo nói nó sẽ thành phím tắt
  nào. Trên Linux, nếu `U` là phím di chuyển thì bộ gõ IBus có thể lấy Ctrl+Shift+U cho mình,
  để gõ một ký tự theo mã của nó.
- **Phím đang có ở ô khác** được lấy khỏi ô đó, ô đó không còn phím, và một thông báo nói
  vậy. Phím mà thành một biến thể Shift, Ctrl, Cmd hay Alt của hai phím di chuyển thì bị từ
  chối, và thông báo nói của ô nào.
- **Không đổi được:** mọi phím tắt khác có Ctrl hoặc Cmd (mới, mở, lưu, undo, cắt, sao chép, dán,
  chọn tất cả, Tới cue, Timeline Breakdown, nhập, xuất, hai cài đặt nhãn, Cài đặt và mở cài
  đặt Đầu ra âm thanh), Delete và Backspace. Khi gõ trong ô chữ, phím đã đổi vẫn không chạy.
- **Cỡ bước** nằm trong cùng mục: số của mỗi bước, một số nguyên từ 1 đến 600, tính bằng
  khung hay giây. Nó được lưu khi nhấn Enter hoặc rời ô, và giá trị Cuebo không nhận thì ô
  trở về giá trị đã lưu.
- **Đặt lại mặc định** trả mọi phím và ba cỡ bước về như cũ cùng lúc.

Phím hiện trên thanh loại cue đi theo phím bạn đã chọn.

## Khi có trục trặc

### Track báo không tìm thấy file nhạc

File đã bị chuyển chỗ, đổi tên, hoặc nằm trên ổ đĩa chưa cắm. Bấm hình tam giác cảnh báo
cạnh tên track trong danh sách track (trình đọc màn hình gọi nó là **Chỉ lại file nhạc của
…**, hoặc **Tìm lại các file bị thiếu của …** khi video Media 2 hay Media 3 cũng bị thiếu),
hoặc **Chỉ file…** ở vùng dạng sóng hay trong phần thông tin track, rồi **Chỉ file…**, và
chọn file. Lưu dự án để
giữ vị trí mới.

Trên Windows, file nằm trên ổ mạng (`\\server\share\…`) chỉ được tìm tự động khi file
dự án nằm trên chính ổ mạng đó. Trường hợp khác, hãy gán ổ mạng thành một ký tự ổ đĩa,
hoặc chỉ lại file. Đây là chủ ý: nhờ vậy một dự án do người khác tạo không thể khiến máy
bạn đăng nhập vào máy chủ do họ chọn.

### Các thông báo

Thông báo hiện ở trên cùng cửa sổ, hoặc trong hộp thoại hay trang Cài đặt đang dùng nếu nó
nói về việc đó (chẳng hạn nhập cue, xuất file hay sao lưu). Ở trên cùng cửa sổ, thông báo
chỉ cho biết việc vừa xảy ra (đã nhập cue, cue bị bỏ, file bị bỏ qua) tự tắt sau 8 giây;
thông báo lỗi ở lại tới khi bạn bấm **Đóng**.

| Thông báo | Nghĩa là |
|---|---|
| *Đây không phải file dự án Cuebo.* | File không phải dự án `.cuebo`, dù tên là gì. |
| *Đây không phải file template của Cuebo.* | File trong thư mục template không phải template, hoặc do bản Cuebo mới hơn tạo ra, hoặc có một loại cue Cuebo không nhận. |
| *Dự án này được tạo bằng bản Cuebo mới hơn.* | Hãy cập nhật Cuebo. Bản cũ không bao giờ mở dự án của bản mới hơn, nên không thể làm hỏng nó. |
| *File dự án này bị hỏng.* | Đúng là dự án Cuebo nhưng nội dung không hợp lệ. Dòng bên dưới nói rõ sai chỗ nào. Không có gì trên đĩa bị thay đổi. |
| *Không đọc hoặc ghi được file.* | Do ổ đĩa, quyền của thư mục, hoặc file không còn. |
| *Định dạng âm thanh này chưa được hỗ trợ.* | Cuebo không nhận ra file là loại âm thanh nó đọc được. |
| *File này không có tiếng.* | File, thường là video, không có tiếng, hoặc track âm thanh của nó không chứa gì. |
| *Không đọc được file âm thanh này.* | Nhận ra định dạng nhưng file bị hỏng. |
| *Không tìm thấy file nhạc.* | Khi xuất file âm thanh: file nhạc của track không nằm ở chỗ dự án ghi; xem [ở trên](#track-báo-không-tìm-thấy-file-nhạc). |
| *File quá lớn: tối đa 8 MB và 50.000 dòng.* | File cue cần nhập lớn hơn mức Cuebo đọc. |
| *File này không phải văn bản.* | File cue cần nhập có những byte mà văn bản không bao giờ có, nên không phải file CSV hay TAB. |
| *Tên này không dùng làm tên file được.* | Tên có ký tự, hoặc có dạng, mà tên file không chứa được. |
| *Đã có file trùng tên.* | Ở đây Cuebo không ghi đè file đó; hãy chọn tên khác. |
| *Một lần xuất file âm thanh khác vẫn đang chạy.* | Chờ nó xong, hoặc hủy nó, rồi mới bắt đầu lần kế. |

Khi không đọc được một dự án trong danh sách gần đây (đã bị chuyển, xóa, hay ổ đĩa không
còn), thông báo còn có nút **Bỏ khỏi danh sách**.

### Điều khác

- **Hộp thoại lưu mở ra lần thứ hai.** Bạn đã gõ tên không có `.cuebo` trong
  **Lưu thành…**, mà đã có sẵn một dự án trùng tên đó kèm đuôi. Cuebo mở lại hộp thoại
  với tên đầy đủ để hệ điều hành hỏi bạn trước khi ghi đè.
- **Cài đặt và danh sách gần đây trở về mặc định.** File `settings.json` hỏng tới mức
  không đọc được. Cuebo đổi tên nó thành `settings.bad.json`, không báo gì, và bắt đầu
  lại. Nếu chỉ một phần của file sai thì chỉ phần đó trở về mặc định.
- **Cài đặt báo *Không đọc được cài đặt*.** File `settings.json` vẫn còn nhưng Cuebo không
  mở được, chẳng hạn khi một chương trình khác đang giữ nó. Cuebo chạy với giá trị mặc định
  và không ghi đè lên file cho tới khi mở lại và đọc được.
- **Track dài mất vài giây mới hiện dạng sóng.** Cuebo đọc cả file một lượt để vẽ.
  Trong lúc đó có dòng *Đang đọc file nhạc…*.
- **Trên macOS, hãy chắc là đã lưu trước khi thoát từ Dock.** Thoát bằng menu hoặc
  Cmd+Q thì Cuebo hỏi về thay đổi chưa lưu; thoát từ biểu tượng trên Dock hoặc đăng
  xuất thì không.
- **Các bản dựng này chưa được ai dùng thử bằng tay trên Windows hay macOS.** Nếu một
  phím tắt hay hộp thoại chạy sai ở đó, hãy mở một issue.

### Gửi log khi báo lỗi

Cuebo ghi những gì trục trặc, và chỗ nó dừng nếu nó tự tắt, vào `cuebo.log` trong thư mục
log của nó (bảng dưới). **Công cụ > Mở thư mục log**, cũng có trong menu Tools của thanh
menu macOS, mở thư mục đó. Đính kèm các file `cuebo*.log` trong đó vào issue.

Dòng mới nhất nằm trong `cuebo.log`. Quá 1 MB, nó thành `cuebo.1.log` và một file mới bắt
đầu; Cuebo giữ ba file cũ, nên thư mục không bao giờ quá khoảng 5 MB. Nếu một chương trình
khác giữ `cuebo.log` không cho dời, các file cũ được để nguyên, Cuebo thử lại sau một lúc, và
quá 2 MB thì ghi lại `cuebo.log` từ đầu. Log có cả lỗi của giao diện, mỗi lỗi một dòng, tối
đa 20 dòng mỗi phút. Ở các dòng đó Cuebo bỏ các thư mục, và ghi `~` thay cho thư mục home và
tên tài khoản của bạn. Các dòng khác vẫn có thể ghi tên các file và thư mục bạn đã dùng, nên có
cả tên tài khoản của bạn trong đường dẫn: hãy đọc trước khi gửi. Cuebo không bao giờ tự gửi nó
đi đâu.

Danh sách đầy đủ hơn về các điểm khác CuePoints và những gì chưa có nằm ở
[known-differences.md](../known-differences.md) (tiếng Anh).

## Cuebo lưu gì ở đâu

| Thứ gì | Ở đâu |
|---|---|
| Dự án | Nơi bạn lưu, dưới dạng file `.cuebo`. Định dạng được mô tả ở [project-file-format.md](../project-file-format.md) (tiếng Anh). |
| Template | `Documents/Cuebo/Templates/`, mỗi template một file `.cuebo-template`. |
| Bản sao lưu | Thư mục `Backups` trong thư mục dữ liệu của Cuebo, hoặc thư mục chọn trong Cài đặt > Sao lưu; xem [Sao lưu](#sao-lưu). |
| Cache của track dài | Thư mục `pcm-cache` trong thư mục dữ liệu của Cuebo; xem [Track dài](#track-dài). |
| Cài đặt và danh sách gần đây | File `settings.json` trong thư mục cấu hình của Cuebo (bảng dưới). |
| Log | `cuebo.log` và tối đa ba file cũ `cuebo.N.log` trong thư mục log của Cuebo (bảng dưới); xem [Gửi log khi báo lỗi](#gửi-log-khi-báo-lỗi). |

| Hệ điều hành | Thư mục cấu hình | Thư mục dữ liệu | Thư mục log |
|---|---|---|---|
| Windows | `%APPDATA%\io.github.nautiam.cuebo\` | `%APPDATA%\io.github.nautiam.cuebo\` | `%LOCALAPPDATA%\io.github.nautiam.cuebo\logs\` |
| macOS | `~/Library/Application Support/io.github.nautiam.cuebo/` | `~/Library/Application Support/io.github.nautiam.cuebo/` | `~/Library/Logs/io.github.nautiam.cuebo/` |
| Linux | `~/.config/io.github.nautiam.cuebo/` | `~/.local/share/io.github.nautiam.cuebo/` | `~/.local/share/io.github.nautiam.cuebo/logs/` |

Trên Windows, WebView2 giữ file riêng của nó cho Cuebo trong
`%LOCALAPPDATA%\io.github.nautiam.cuebo\EBWebView\`, khoảng 33 MB, và gỡ cài đặt không xóa
thư mục này.

Cuebo không có tài khoản và không gửi gì đi đâu. Nó chỉ đưa lên mạng Art-Net timecode, khi
**Gửi Art-Net timecode** đang bật, và các thông điệp OSC của cue, khi **Gửi OSC** đang bật,
cùng các thông điệp trạng thái khi **Gửi trạng thái** cũng bật. Nó chỉ nghe OSC khi
**Nghe lệnh** đang bật, và chỉ trả lời `ping` và `version` cho máy hỏi. Nó chỉ nghe Art-Net
timecode (cổng 6454) khi **Nguồn** của **Timecode vào** là **Art-Net timecode**. Video đến
từ một máy chủ nhỏ trên 127.0.0.1, chỉ chính máy này với tới được.
