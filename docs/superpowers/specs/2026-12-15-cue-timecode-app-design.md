# Thiết kế: ứng dụng mã nguồn mở đặt cue và phát timecode theo nhạc

Ngày: 2026-12-15. Trạng thái: chờ duyệt.

Tên sản phẩm: **Cuebo**, chủ dự án chốt ngày 2026-12-15 (xem mục 12). Chưa kiểm tra trùng nhãn hiệu; kho mã là `github.com/nautiam/cuebo`.

Quy ước: "(chủ dự án)" là điều chủ dự án đã nói. "(đề xuất)" là quyết định của người viết thiết kế, chủ dự án chưa xác nhận riêng từng điểm.

## 1. Mục đích

Một ứng dụng desktop mã nguồn mở, miễn phí, để người lập trình ánh sáng, video, pháo:

1. nạp file nhạc làm tham chiếu,
2. đặt cue lên nhạc,
3. phát timecode khóa vào nhạc để thiết bị (bàn điều khiển, media server) tự chạy theo.

Lý do làm: phần mềm đang làm tốt việc này là CuePoints (trả phí, đóng mã nguồn) và QTracks (miễn phí nhưng đóng mã nguồn, chỉ xuất cho grandMA3). Chưa có công cụ mã nguồn mở nào vừa đặt cue trên waveform vừa phát timecode. (chủ dự án: làm sản phẩm mã nguồn mở, không bán.)

Người dùng mục tiêu: người đã quen CuePoints phải ngồi vào dùng được ngay, không phải học lại. (chủ dự án)

## 2. Mục tiêu, ngoài phạm vi, điều phải tránh

### Mục tiêu

- Timecode khóa vào nhạc: LTC chính xác theo từng mẫu âm thanh so với nhạc khi ra cùng một thiết bị âm thanh. Đây là tính năng quan trọng nhất. (chủ dự án)
- Chạy trên Windows và macOS; Linux cũng được hỗ trợ nếu làm được. Khi phải chọn, ưu tiên Windows và macOS. (chủ dự án)
- Dùng được cho cả lập trình, tập và phát timecode trong buổi diễn thật. (chủ dự án)
- Bố cục, luồng thao tác, phím tắt, tên cột, tên mục cài đặt bám sát CuePoints V2 nhiều nhất có thể. (chủ dự án)
- Giao diện có tiếng Anh và tiếng Việt, đổi được khi đang chạy. (chủ dự án)
- Mã nguồn mở, không tài khoản, không kích hoạt, không thu thập dữ liệu. (chủ dự án + đề xuất)

### Ngoài phạm vi (không làm, kể cả về sau, trừ khi chủ dự án đổi ý)

- Đồng bộ đám mây, tài khoản, phân quyền nhiều người.
- Ghi hình buổi tập, đọc cue từ video (OCR), NDI.
- Đọc file dự án của CuePoints. Định dạng đó không công bố; người dùng chuyển cue sang bằng CSV/TAB.
- Bán, cấp phép, giới hạn tính năng.

### Điều phải tránh

- Timecode trôi, giật hoặc nhảy khung khi đang phát. Một bản đẹp mà timecode không đáng tin là thất bại.
- Người dùng CuePoints bấm phím quen tay mà ra hành vi khác.
- Sao chép tài sản của CuePoints (xem mục 4). Dự án mã nguồn mở không được tạo rủi ro pháp lý cho người đóng góp.

## 3. Ràng buộc

- Máy phát triển chính chạy Linux. Bản Windows và macOS được build bằng GitHub Actions. Kiểm tra với card âm thanh và thiết bị thật phải làm trên máy của chủ dự án.
- Chủ dự án có: máy Windows, máy Mac, card âm thanh nhiều kênh, bàn điều khiển hoặc phần mềm onPC nhận timecode.
- Linux: phát hành dạng AppImage và .deb, âm thanh qua ALSA/PipeWire/JACK tùy `cpal` hỗ trợ. (đề xuất)
- Không có thiết bị nhận timecode trong môi trường phát triển. Kiểm chứng tự động dựa vào việc giải mã ngược tín hiệu do chính ứng dụng tạo ra (mục 10).
- Hệ điều hành tối thiểu: Windows 10 64-bit, macOS 11 (bản universal cho Intel và Apple Silicon). (đề xuất)

## 4. Giới hạn của việc "tham khảo CuePoints"

Được làm giống: cách bố trí các vùng trên màn hình, luồng thao tác, phím tắt mặc định, tên cột và tên tùy chọn mang tính mô tả chức năng, giá trị mặc định, định dạng nhập/xuất công khai (CSV, TAB, XML của bàn điều khiển).

Không được lấy: tên "CuePoints" và từ "CuePoint" (ứng dụng này gọi là "cue"), logo, biểu tượng, hình ảnh, bảng màu nhận diện, câu chữ trong tài liệu hướng dẫn, mã nguồn, file cài đặt. Biểu tượng dùng một bộ icon mã nguồn mở. Màu nền tối là quy ước chung của phần mềm sân khấu nên dùng được, nhưng bảng màu là của riêng dự án.

Tài liệu của dự án được phép viết "tương thích thao tác với người dùng CuePoints" như một mô tả sự thật, không dùng tên họ trong tên sản phẩm hay logo.

### Nguồn tham chiếu hành vi

- Nguồn chuẩn là tài liệu công khai của CuePoints V2 tại `cuepoints.com/docs` (các trang getting-started, cues, tracks-media, playback, timecode, audio-output, keyboard-shortcuts, settings, templates, importing, exporting, backup) và ảnh chụp màn hình trên trang chủ của họ. Bản Viewer miễn phí dùng để đối chiếu hành vi khi cần.
- Chỗ nào tài liệu của họ không nói rõ, người xây tự quyết theo hướng ít gây bất ngờ nhất và ghi vào một danh sách "khác biệt đã biết" trong kho mã.
- Trước mỗi giai đoạn, lập danh sách đối chiếu cho từng màn hình (vùng, cột, phím tắt, giá trị mặc định) từ các trang trên; đó là tiêu chí nghiệm thu về độ giống.

## 5. Các cách xây dựng đã cân nhắc

| | A. Tauri + lõi âm thanh Rust | B. Electron + Web Audio | C. JUCE (C++) |
|---|---|---|---|
| Giao diện | Web (TypeScript) | Web (TypeScript) | C++ tự vẽ |
| Độ chính xác LTC | Theo từng mẫu | Tốt, phụ thuộc Chromium | Theo từng mẫu |
| Chọn kênh ra trên card | Đầy đủ, thêm được ASIO | Hạn chế, không ASIO | Đầy đủ, ASIO có sẵn |
| MIDI Timecode | Luồng riêng | Web MIDI, dễ rung giờ | Có sẵn |
| Tốc độ làm giao diện | Nhanh | Nhanh nhất | Chậm |
| Mã timecode dùng lại được | Chỉ tham khảo | Dùng thẳng gói MIT của Timecode Toolbox | Không |

**Chọn A.** Chủ dự án được hỏi hai lần và không chọn, chỉ nêu yêu cầu về kết quả, nên đây là quyết định của người viết thiết kế. Lý do: tính năng quan trọng nhất là timecode khóa vào nhạc, và lõi âm thanh riêng cho phép kiểm soát trực tiếp thay vì phụ thuộc trình duyệt nhúng. Timecode Toolbox (cách B) từng phải sửa lỗi "khung LTC hỏng mỗi giây một lần". Cách C chắc nhất về âm thanh nhưng làm giao diện giống CuePoints bằng C++ chậm hơn nhiều.

Rủi ro của A chưa được kiểm chứng: thư viện âm thanh Rust (`cpal`) ra nhiều kênh trên Windows và macOS. Giai đoạn 0 (mục 9) tồn tại để kiểm chứng điều này trước khi xây phần còn lại. Nếu giai đoạn 0 thất bại, quay lại bàn với chủ dự án, phương án dự phòng là B.

## 6. Kiến trúc

```
┌──────────────────────── Giao diện (WebView) ────────────────────────┐
│ React + TypeScript + Vite                                           │
│ Kho trạng thái dự án (tracks, cue types, cues) + undo/redo          │
│ Waveform/timeline (canvas) · Bảng cue · Cài đặt · i18n (en, vi)     │
└───────────────▲──────────────────────────────┬──────────────────────┘
        sự kiện │ (vị trí, timecode, mức âm)   │ lệnh (play, seek, nạp track,
                │                              ▼        định tuyến, lưu file)
┌───────────────┴──────────── Lõi Rust (Tauri) ───────────────────────┐
│ engine    : giải mã file, lấy mẫu lại, callback âm thanh, transport │
│ timecode  : toán SMPTE, mã hóa LTC, MTC, gói Art-Net (thuần, không I/O) │
│ outputs   : luồng MTC (MIDI), luồng Art-Net (UDP)                   │
│ project   : đọc/ghi file dự án, sao lưu, nhập/xuất CSV/TAB          │
└─────────────────────────────────────────────────────────────────────┘
```

Các quyết định chính (đề xuất):

- **Đồng hồ gốc là bộ đếm mẫu của callback âm thanh.** Mọi thứ khác (LTC, MTC, Art-Net, kim phát trên giao diện) suy ra từ nó. Không dùng đồng hồ hệ thống để tính timecode.
- **LTC được tạo trong cùng callback với nhạc** và ghi vào kênh được gán, nên khóa với nhạc theo từng mẫu khi cùng thiết bị.
- **MTC và Art-Net** chạy trên luồng riêng, lấy vị trí từ đồng hồ gốc, có bù độ trễ đầu ra của thiết bị âm thanh, cộng thêm độ lệch do người dùng chỉnh cho từng đầu ra (tính bằng khung).
- **Giao diện giữ tài liệu dự án** (tracks, loại cue, cue) và undo/redo. Lõi Rust chỉ biết những gì cần để phát: file media, offset, frame rate, pre-roll, định tuyến. Lõi không cần biết cue ở bản đầu vì chưa có tính năng bắn lệnh theo cue.
- **Gói `timecode` thuần túy, không I/O**, để kiểm thử được hoàn toàn trên Linux.
- Thư viện dự kiến: `cpal` (ra âm thanh), `symphonia` (giải mã WAV/MP3/FLAC/AAC-M4A/OGG), `rubato` (lấy mẫu lại), `midir` (MIDI). Người xây được đổi thư viện nếu có lý do, miễn giữ các quyết định trên.
- Giao diện: React + TypeScript. (chủ dự án đã chốt React)

### Hành vi timecode

- Frame rate hỗ trợ: 24, 25, 29.97 drop-frame, 30. Mặc định cho track mới: 30 (giống CuePoints).
- Timecode của một track = offset của track + vị trí phát, làm tròn xuống khung.
- Pre-roll: phát timecode trong N giây trước điểm đầu track, khi đó nhạc im lặng. Đơn vị giây, mặc định 0.
- LTC: 80 bit mỗi khung, mã hóa biphase-mark, liên tục pha khi đang phát; khi nhảy vị trí thì bắt đầu lại ở biên khung. Có chỉnh mức (mặc định −18 dBFS) và nút tắt nhanh.
- MTC: gửi quarter-frame khi đang phát, gửi full-frame khi nhảy vị trí hoặc dừng.
- Art-Net: gói ArtTimeCode mỗi khung, UDP cổng 6454, gửi broadcast hoặc tới một IP, có chọn giao diện mạng.
- Ba đường ra chạy được cùng lúc.
- Khi tạm dừng: LTC im, MTC và Art-Net ngừng gửi (sau một gói vị trí cuối).
- Thiết bị âm thanh biến mất khi đang phát: tạm dừng và báo trạng thái, không tự chuyển thiết bị.
- Khi đang phát, ứng dụng chặn máy tự ngủ.

### Chạy show thật

Chủ dự án muốn dùng ứng dụng để phát timecode trong buổi diễn, không chỉ để lập trình. Các điểm dưới đây là đề xuất về cách đáp ứng.

- **Hết track:** cài đặt chung có ba lựa chọn: dừng (mặc định), tự phát track kế, hoặc chuyển sang track kế rồi chờ bấm Play. Mỗi track ghi đè được lựa chọn này.
- **Timecode giữa các track:** mỗi track giữ offset riêng (ví dụ track 1 ở 01:00:00:00, track 2 ở 02:00:00:00), đây là cách làm quen thuộc của nghề. Khi tự chuyển track, timecode nhảy sang offset của track kế. Không có chế độ timecode chạy liên tục xuyên các track.
- **Chuyển track không hụt:** track kế được giải mã sẵn trước khi track hiện tại kết thúc; callback âm thanh không đọc đĩa.
- **Show Mode:** một công tắc khóa mọi thao tác sửa (thả, dời, xóa cue, sửa track, phím thả cue 1–0). Chỉ còn điều khiển phát và đi tới cue. Thoát ứng dụng hoặc tắt Show Mode khi đang phát phải xác nhận.
- **Không làm gián đoạn âm thanh:** lưu file, tự sao lưu và vẽ giao diện không được chặn luồng âm thanh.
- CuePoints không có Show Mode trong tài liệu công khai; đây là phần thêm, mặc định tắt nên không làm người dùng CuePoints bỡ ngỡ.

### Định tuyến âm thanh

- Bản đầu dùng một thiết bị ra. Mỗi kênh của thiết bị được gán một trong năm giá trị, giống CuePoints: Mute, Track Audio Left, Track Audio Right, Track Audio Mono, LTC.
- Phải chạy được trên thiết bị chỉ có 2 kênh (loa laptop, card stereo): nhạc gộp mono ra một bên, LTC ra bên kia. Đây là trường hợp dùng phổ biến khi lập trình bằng laptop.
- Windows dùng WASAPI, macOS dùng CoreAudio. ASIO không nằm trong giai đoạn 1. Nếu giai đoạn 0 cho thấy WASAPI không mở được đủ kênh của card nhiều kênh thì ASIO được kéo vào giai đoạn 1.
- MTC tới phần mềm trên cùng máy: macOS và Linux tự tạo cổng MIDI ảo. Windows không có cổng ảo sẵn, hướng dẫn sử dụng ghi rõ cần cài loopMIDI. MTC ra cổng MIDI phần cứng thì không cần gì thêm.

### Dung sai

- LTC so với nhạc trên cùng thiết bị: lệch không đổi, trong ±1 mẫu.
- MTC: quarter-frame không bao giờ sai thứ tự; độ rung dưới 2 ms ở 99% số gói. Luồng gửi chạy ở mức ưu tiên cao.
- Art-Net: mỗi khung một gói, độ rung dưới 5 ms ở 99% số gói khi đo tại máy gửi.
- Không trôi dài hạn: vì cả ba đường ra suy từ đồng hồ âm thanh, sau 30 phút phát liên tục vị trí MTC và Art-Net lệch so với LTC dưới 1 khung.

## 7. Giao diện

Bố cục bám theo cửa sổ chính của CuePoints V2:

```
┌──────────┬─[···]─[Lighting][Video][Pyro][Choreo][Notes]…──────────┬──────────────────────┐
│ TRACKS   │  thước timecode                                        │        03:02:41:04   │
│ 1. Intro │  ▼   ▼ ▼     ▼      ▼   ▼     (cue = ghim màu + vạch)  │ 25 FPS   1.1s  -2.1s │
│ 2. …     │  ~~~~~~ waveform ~~~~~~ (tam giác mờ = thời gian fade) ├──────────────────────┤
│ 7. ▌đang │  [=== vùng zoom ===]                                   │ TIME  CUE TYPE LABEL │
│   chọn   ├────────────────────────────────────────────────────────┤ …     …        …  FADE│
│ …        │  Vùng dưới waveform:                                   │ (dòng đang phát được │
│          │  bản đầu: Timeline Breakdown (mỗi loại cue một hàng)   │  tô sáng, tự cuộn)   │
│          │  + nhãn cue kế tiếp và đếm ngược cỡ lớn                │                      │
│ + New    │  về sau: video                                         │                      │
│ ··· Edit │                                                        │                      │
├──────────┴────────────────────────────────────────────────────────┴──────────────────────┤
│ [⚙]   2:44 ━━━━━━━━━━━ tên track ━━━━━━━ 1:33    |◀ ↺ ▶ ↻ ⟲ A-B     OUT ━━●━  LTC ━●━ 0dB│
└──────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Trái:** danh sách track có số thứ tự và màu, kéo để đổi thứ tự, thả file vào để tạo track, nút New Track và Edit.
- **Trên:** thanh các loại cue dạng nhãn màu; bấm để thả cue, Alt-bấm để solo, menu ba chấm để thêm, sắp xếp, ẩn/hiện, khóa.
- **Giữa trên:** waveform với thước timecode, cue là ghim màu, kéo để dời, Alt-kéo để sao chép, vùng zoom bên dưới, vòng lặp A–B.
- **Giữa dưới:** ở CuePoints đây là vùng video. Bản đầu chưa có video nên vùng này hiện Timeline Breakdown và đếm ngược cỡ lớn. Khi có video (giai đoạn 4) thì giống CuePoints.
- **Phải:** đồng hồ timecode lớn, frame rate, đếm ngược tới cue kế và từ cue trước; bên dưới là bảng cue.
- **Dưới:** nút cài đặt, thanh tiến độ có thời gian đã qua và còn lại, nút điều khiển phát, âm lượng nhạc, mức LTC và nút tắt LTC.
- **Màn hình khởi động:** dự án gần đây, New Project, Open, chọn template.
- **Cửa sổ cài đặt:** danh sách mục bên trái, nội dung bên phải, không có nút Save, có Restore Defaults cho từng mục. Các mục: Cues, Tracks, Backup, Shortcuts, Audio Output, Timecode, và thêm mục Language.

### Bảng cue

- Cột luôn hiện: TIME (HH:MM:SS:FF, đã cộng offset), CUE TYPE (theo màu loại), LABEL.
- Cột tùy chọn ở bản đầu: CUE (số cue, cho phép thập phân), FADE, NOTE. Bật/tắt và sắp xếp trong cài đặt.
- Bấm vào TIME để đưa kim phát tới cue. Lên/xuống để đi từng cue. Enter áp dụng, Esc hủy, Tab và mũi tên di chuyển giữa các ô.
- Chọn nhiều bằng Cmd/Ctrl-bấm, chọn dải bằng Shift-bấm. Cắt, sao chép, dán, undo, redo.
- Số cue: gõ `10+1` để đánh số lại từ dòng đó, bắt đầu từ 10, bước 1. Có lệnh đánh số liên tiếp cho vùng chọn.
- Fade: gõ `+` để fade kéo dài tới cue kế tiếp; gõ `1/2` cho fade lên 1 giây, xuống 2 giây.

### Phím tắt mặc định

Giống CuePoints. Trên Windows và Linux, Cmd thành Ctrl, Option thành Alt.

| Hành động | Phím |
|---|---|
| Play / Pause | Space |
| Lùi / tiến kim phát | ← / → (nhỏ), Shift (vừa), Cmd/Ctrl (lớn) |
| Cue trước / kế | ↑ / ↓ |
| Về đầu track | , |
| Track trước / kế | < / > |
| Bật/tắt quay về điểm bắt đầu khi dừng | R |
| Dời cue đang chọn tới kim phát | S |
| Đặt nhãn cue | L |
| Đặt fade cue | F |
| Thả cue theo loại | 1–0 (tự gán cho 10 loại đang hiện đầu tiên) |
| New Track / Open / Save / Save As | Cmd+N / O / S / Shift+S |
| Import cue từ file / Export | Cmd+Shift+I / Cmd+Shift+E |
| Settings / Audio Output | Cmd+, / Cmd+Shift+, |
| Sửa track hiện tại / Go to Cue | Cmd+E / Cmd+G |
| Timeline Breakdown | Cmd+T |
| Bật/tắt đặt nhãn khi tạo cue | Cmd+Option+L |
| Bật/tắt tạm dừng khi đặt nhãn | Cmd+Option+P |

Nhóm phím phát và thả cue cho người dùng gán lại trong Settings > Shortcuts. Bước nhảy kim phát mặc định: 1 khung, 10 khung, 5 giây (CuePoints không công bố giá trị mặc định; đây là ví dụ trong tài liệu của họ).

### Ngôn ngữ

- Tiếng Anh và tiếng Việt. Lần đầu chạy theo ngôn ngữ hệ điều hành, đổi được trong Settings mà không cần khởi động lại.
- Toàn bộ chuỗi giao diện nằm trong file ngôn ngữ, không viết cứng trong mã.
- Trong bản tiếng Việt, thuật ngữ nghề giữ nguyên tiếng Anh: Cue, Timecode, LTC, MTC, Art-Net, Fade, Offset, Pre-roll, Track, Frame rate. Lý do: ê-kíp sân khấu Việt Nam dùng các từ này hằng ngày. (đề xuất)
- Tên loại cue mặc định (Lighting, Sound, Video, Pyro, Choreo, Notes, Standby) giữ tiếng Anh ở cả hai ngôn ngữ vì chúng được xuất sang bàn điều khiển. (đề xuất)

## 8. Dữ liệu và file

- Một dự án là một file JSON có số phiên bản lược đồ, phần mở rộng đặt theo tên sản phẩm khi đã chốt. Chứa: danh sách track (tên, màu, đường dẫn media, offset, frame rate, pre-roll), loại cue (tên, màu, thứ tự, ẩn/khóa), cue (track, thời điểm tính bằng khung so với đầu track, loại, nhãn, số cue, fade lên/xuống, ghi chú).
- Mô hình dữ liệu để sẵn chỗ cho ba khe media mỗi track (chính, phụ 1, phụ 2) dù bản đầu chỉ dùng khe chính là âm thanh.
- Media không nằm trong file dự án. Lưu đường dẫn tương đối so với file dự án, kèm đường dẫn tuyệt đối dự phòng. Thiếu file thì có hộp thoại chỉ lại vị trí.
- Cài đặt (thiết bị âm thanh, timecode, phím tắt, ngôn ngữ) lưu theo máy, không theo dự án.
- Tự sao lưu: bật mặc định, mỗi 5 phút, giữ 20 bản, đặt tên theo ngày giờ, mở lại bằng Open. (đề xuất giá trị)
- Template: bộ loại cue (tên, màu, thứ tự), lưu trong thư mục Documents của ứng dụng; nạp template thì cộng thêm vào loại hiện có, không thay thế.
- Nhập cue: CSV và TAB vào track hiện tại, có bước ghép cột (timecode, tên cue, số cue, fade). Đây là đường chuyển dữ liệu từ CuePoints sang.
- Xuất cue: CSV và TAB; chọn loại cue và track cần xuất; tùy chọn một file cho mỗi track; thời gian xuất đã cộng offset của track.
- Bố cục file xuất là của riêng dự án, không cần trùng với CuePoints: UTF-8, có dòng tiêu đề, các cột Track, Time (HH:MM:SS:FF), Cue, Type, Label, Fade, Note. CuePoints không công bố bố cục CSV của họ.
- Bước ghép cột khi nhập phải nhận được file có hoặc không có dòng tiêu đề, timecode dạng HH:MM:SS:FF hoặc giây thập phân. Dữ liệu mẫu để kiểm thử lấy từ bản Viewer miễn phí của CuePoints (xuất được 10 cue) khi có máy chạy được nó.

## 9. Phạm vi từng giai đoạn

Mỗi giai đoạn kết thúc bằng một bản chạy được.

- **Giai đoạn 0, bản thử kỹ thuật:** phát một file nhạc ra kênh 1–2 và LTC ra kênh khác trên cùng thiết bị, đo độ lệch bằng cách thu lại và giải mã. Mục đích là kiểm chứng `cpal` trên Windows và macOS. Mã của bản thử là mã bỏ đi.
  - Hình thức: một chương trình thử đóng gói sẵn, chủ dự án chạy trên máy thật, chương trình ghi ra một file báo cáo (thiết bị, số kênh mở được, thống kê thời gian callback, số lần hụt đệm). Nếu có dây nối vòng từ đầu ra về đầu vào thì chương trình thu lại và giải mã LTC để đo độ lệch.
  - Đạt khi trên cả hai hệ điều hành: mở được thiết bị và gán kênh theo ý muốn, kể cả thiết bị 2 kênh; phát 10 phút không hụt đệm; LTC giải mã lại không sai khung nào.
  - Chỉ chuyển sang phương án B khi `cpal` hỏng ở mức cơ bản (không mở được thiết bị, âm thanh vỡ). Thiếu kênh trên WASAPI không phải lý do chuyển sang B, vì B cũng không có ASIO; khi đó thêm ASIO vào A.
  - Trong lúc chờ kết quả giai đoạn 0, các phần không phụ thuộc âm thanh của giai đoạn 1 (gói `timecode`, mô hình dữ liệu, giao diện) vẫn làm song song.
- **Giai đoạn 1, bản đầu dùng được,** chia hai mốc:
  - **1A, lập trình:** dự án, track, waveform, loại cue, bảng cue, phát nhạc, timecode ra (LTC, MTC, Art-Net), định tuyến kênh trên một thiết bị, nhập/xuất CSV/TAB, cài đặt, sao lưu, template, hai ngôn ngữ, bộ cài cho Windows, macOS và Linux.
  - **1B, chạy show:** hành vi hết track, nạp sẵn track kế, Show Mode. Bản phát hành công khai đầu tiên ra sau mốc này.
- **Giai đoạn 2, xuất sang bàn điều khiển:** grandMA3 trước, sau đó grandMA2, ETC Eos, ChamSys, Hog 4, Avolites; marker Reaper; nhập XML của MA2/MA3/Hog 4; cột TRIGGER/TRIGDELAY (cue nối tiếp); xuất file âm thanh có LTC (chỉ LTC, LTC bên trái, LTC bên phải).
- **Giai đoạn 3, đồng bộ hai chiều:** nhận timecode (LTC, MTC, Art-Net) và chạy theo; đọc LTC có sẵn trong file; OSC vào/ra và cột OSC, COMMAND; nhiều thiết bị âm thanh cùng lúc.
- **Giai đoạn 4, hình ảnh:** phát video, khe media phụ, cửa sổ đếm ngược tách rời, overlay.

Thứ tự bàn điều khiển ở giai đoạn 2 phụ thuộc vào thiết bị chủ dự án có để thử (mục 12).

## 10. Kiểm thử

- **Gói `timecode`:** kiểm thử đơn vị cho toán SMPTE (kể cả drop-frame qua mốc phút và mốc 10 phút), và kiểm thử khứ hồi: mã hóa LTC rồi giải mã lại phải ra đúng chuỗi khung. Gói MTC và Art-Net so với byte mẫu theo đặc tả.
- **Lõi phát:** chạy lõi ở chế độ kết xuất ngoại tuyến (không cần card âm thanh), kết xuất vài giây ra bộ đệm, khẳng định biên khung LTC trùng đúng vị trí mẫu của nhạc, kể cả sau khi nhảy vị trí và khi có pre-roll.
- **Giao diện:** kiểm thử đơn vị cho thao tác cue (dời, sao chép, đánh số lại, cú pháp fade), ghép cột CSV, undo/redo.
- **CI:** build và chạy kiểm thử trên Windows, macOS, Linux ở mỗi lần đẩy mã.
- **Thủ công trước mỗi bản phát hành:** danh sách kiểm tra trên máy thật: LTC vào một thiết bị nhận, MTC vào một phần mềm nhận, Art-Net vào một bàn điều khiển hoặc phần mềm onPC, phát liên tục 30 phút không trôi.

## 11. Để người xây quyết định

- Cấu trúc thư mục, tên module, công cụ quản lý trạng thái phía giao diện.
- Cách tính và lưu đệm đỉnh waveform, cách vẽ canvas.
- Định dạng sự kiện và lệnh giữa giao diện và lõi.
- Bảng màu, bộ icon mã nguồn mở, phông chữ (phải hiển thị tốt tiếng Việt có dấu).
- Màu mặc định của từng loại cue.
- Công cụ đóng gói, ký số bộ cài (có thể phát hành không ký ở bản đầu, ghi rõ trong hướng dẫn cài).

## 12. Chờ chủ dự án quyết định

Đã chốt ngày 2026-12-15:

- **Giấy phép:** GPL-3.0-or-later.
- **Framework giao diện:** React.
- **Cách dùng:** cả lập trình, tập và chạy show thật.
- **Nền tảng:** Windows, macOS, và Linux nếu làm được.
- **Tên sản phẩm:** Cuebo. Dùng cho tên kho mã, phần mở rộng file dự án và tên bộ cài. Chưa kiểm tra trùng nhãn hiệu; nên kiểm tra trước bản phát hành công khai đầu tiên.

Còn mở, không chặn giai đoạn 0 và 1:

1. **Dòng bàn điều khiển cụ thể** chủ dự án có để thử. Quyết định thứ tự xuất sang bàn điều khiển ở giai đoạn 2.
