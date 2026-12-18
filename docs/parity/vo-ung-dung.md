# Đối chiếu với CuePoints V2: vỏ ứng dụng

Phạm vi: các màn hình của kế hoạch 3 (`docs/superpowers/plans/2026-12-15-app-shell-and-project.md`), làm mới ngày 2026-12-17 cho các kế hoạch 5 đến 7 (phát âm thanh, timecode ra, chạy show), rồi cho các kế hoạch 9 đến 13 (timecode vào, OSC, nhiều thiết bị âm thanh, video), kế hoạch 14 (vòng lặp A–B) và kế hoạch 15 (đồng hồ mức), và ngày 2026-12-18 cho kế hoạch 18 (tiếng của khe Media 2 và Media 3). Nguồn là tài liệu công khai của CuePoints, đọc ngày 2026-12-15, mô tả lại bằng lời của dự án. "Không nêu" nghĩa là các trang đã đọc không nói tới.

Trạng thái: `giống`, `khác có chủ ý`, `giả định` (họ không nêu, Cuebo tự chọn; ghi ở `docs/known-differences.md`), `về sau` (giai đoạn ở `docs/roadmap.md`; nếu roadmap chưa xếp thì ghi là chưa xếp). Các dòng từng ghi `kế hoạch 4` đã cập nhật theo bản đã xây ngày 2026-12-16; chi tiết ở `docs/parity/cue.md`.

Nguồn:

- [docs]: https://cuepoints.com/docs
- [tracks]: https://cuepoints.com/docs/tracks-media
- [playback]: https://cuepoints.com/docs/playback
- [keys]: https://cuepoints.com/docs/keyboard-shortcuts
- [cues]: https://cuepoints.com/docs/cues
- [timecode]: https://cuepoints.com/docs/timecode
- [home]: https://cuepoints.com
- [osc]: https://cuepoints.com/docs/osc, đọc cho kế hoạch 11
- [audio-output]: https://cuepoints.com/docs/audio-output, đọc cho kế hoạch 12 (nhiều thiết bị âm thanh)
- [notes-overlay]: https://cuepoints.com/docs/overlays, đọc cho kế hoạch 13 (Notes Overlay)
- [release-notes]: https://cuepoints.com/docs/release-notes, đọc cho kế hoạch 13 (video, cửa sổ video)
- Trang [tracks] (tracks-media) được đọc lại cho kế hoạch 13 (hai khe media phụ)

Các trang templates và importing đã đọc ở kế hoạch 4; chúng nằm trong danh sách nguồn của `docs/parity/cue.md`.

Chưa đọc: recording, collaboration, licences. Đọc khi làm kế hoạch có tính năng tương ứng.

## Màn hình khởi động và dự án

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Danh sách dự án gần đây | Có, ở một bên màn hình khởi động [docs] | Có | giống |
| New Project, Open | Có [docs] | Có | giống |
| Chọn template khi tạo dự án | Có [docs] | Có, ô chọn cạnh New Project ở màn hình khởi động | giống |
| Trạng thái đăng nhập, bản Viewer giới hạn 10 cue | Có [docs] | Không có tài khoản, không giới hạn | khác có chủ ý |
| Tự cập nhật, thông báo bản mới | Có [docs] | Không gọi mạng | khác có chủ ý |
| Phần mở rộng file dự án | Không nêu | `.cuebo` | khác có chủ ý |
| Hỏi khi đóng lúc chưa lưu | Không nêu | Save, Don't Save, Cancel | giả định |
| Tự sao lưu | Không nêu ở các trang đã đọc | Có; 5 phút, 20 bản cho mỗi dự án (xem `cue.md`, mục Sao lưu) | giả định |

## Danh sách track

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Mỗi dòng: số thứ tự, tên, màu | Có [tracks] | Có | giống |
| Thả nhiều file vào danh sách, mỗi file một track | Có [tracks] | Có, theo thứ tự tên file | giống |
| Tên track lấy từ tên file | Có [tracks] | Có, bỏ phần mở rộng | giống |
| Kéo để đổi thứ tự, số tự đánh lại | Có [tracks] | Có | giống |
| Ba khe media mỗi track (chính, phụ 1, phụ 2), nhận âm thanh hoặc video | Có [tracks] | File dự án có đủ ba khe, và từ phiên bản 6 khe phụ có offset (giây) và ẩn hiện. Khe chính là nhạc và bắt buộc. Từ kế hoạch 18, hai khe phụ là **Media 2** và **Media 3** (trước là Video 1, Video 2), nhận file âm thanh (wav, mp3, flac, m4a, aac, ogg) hoặc video (mp4, m4v, mov, webm); tiếng của chúng phát cùng nhạc, cộng vào Track Audio, mỗi khe có offset, thanh âm lượng, **Mute** và (với video) **Show**; file dự án phiên bản 8 có `gainDb` và `muted`. Vùng video và cửa sổ video (kế hoạch 13), tiếng của khe phụ: có trong mã, chưa thử trên máy thật | khác một phần |
| Media có LTC ghi sẵn (striped media): hỏi khi thêm file | Có [tracks] [timecode] | Có: khi thêm file âm thanh, hỏi một câu cho cả lượt "Media này có LTC ghi sẵn không?", mặc định "Không có LTC". "Có LTC" mở hộp nhiều dòng đặt frame rate, offset và tách kênh LTC khỏi nhạc, dạng sóng và file xuất, trong một bước undo; nếu đã chọn "Không có" mà bộ dò vẫn thấy LTC thì chi tiết track hiện một dòng báo | giống |
| Cuebo có phát lại LTC có sẵn trong file | Không nêu | Không: LTC, MTC và Art-Net luôn được tạo từ offset của track | giả định |
| Rate của LTC trong file | Không nêu | Nhận 24, 25, 29.97 DF, 30; 23.976 và 29.97 không drop chỉ được báo, không tự đổi | giả định |
| Đặt màu track | Bấm phải hoặc menu Track [tracks] | Trong hộp thoại track | khác có chủ ý |
| Nhân đôi track | Bấm phải [tracks] | Nút trong hộp thoại track; chép cả cue | khác có chủ ý |
| Thay file media của track | Bấm phải [tracks] | Trong hộp thoại track và hộp thoại chỉ lại file | giống |
| Xóa track | Không nêu | Trong hộp thoại track, có xác nhận | giả định |
| Đổi tên tại chỗ | Không nêu (đổi trong Edit track) | Bấm đúp tên, và trong hộp thoại | khác có chủ ý |
| Cách hiện số và tên track (cài đặt) | Có [tracks] | Ba lựa chọn trong Settings > Tracks; mặc định số và tên | giả định |
| Định dạng file nhận | Không nêu | wav, mp3, flac, m4a, aac, ogg | giả định |
| Độ dài track tối đa | Không nêu | Tới 4 giờ (kế hoạch 17); track tới 90 phút nằm trong bộ nhớ, dài hơn thì đọc một lần vào cache trên đĩa (giới hạn 20 GB lúc đầu, đổi được trong Audio Output), rồi phát từ đó; dài hơn 4 giờ thì bị từ chối; WAV lớn hơn 4 GB (RF64) chưa đọc được | giả định |

## Hộp thoại track

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Mở bằng Edit hoặc Cmd+E | Có [tracks] | Có | giống |
| Trường: Track Name, Offset, Framerate, Pre-roll | Có [tracks] | Có, thêm màu và file nhạc | giống |
| Frame rate mặc định của track mới | Theo cài đặt, 30 FPS [tracks] | Theo cài đặt, 30 | giống |
| Offset mặc định | Không nêu | `00:00:00:00` | giả định |
| Pre-roll mặc định | Không nêu | 0 giây | giả định |
| Các frame rate có trong danh sách | Không nêu | 24, 25, 29.97 DF, 30 | giả định |
| Đổi offset, frame rate, pre-roll có hiệu lực ngay | Có [tracks] [timecode] | Có; cue giữ nguyên vị trí theo thời gian thật | giống |
| Edit All Tracks (đi lần lượt từng track) | Có [tracks] | Có: lệnh **Edit All Tracks…** (menu dự án, và menu Track trên macOS) mở hộp thoại track ở track đầu, rồi nút track trước, track sau; không có phím. Mục ở menu dự án tắt khi chưa có track hay trong Show Mode; mục ở menu macOS lúc nào cũng bấm được, nhưng không làm gì khi chưa có track, khi Show Mode bật, hoặc khi đang mở một hộp thoại | giống |
| Bật bộ phát LTC theo track | Có [timecode] | Không bật theo từng track: LTC đi cùng nhạc của track đang phát, trên kênh gán LTC ở Settings > Audio Output; tắt chung bằng Mute LTC (thanh dưới hoặc Settings > Timecode) | khác có chủ ý |

## Waveform và thước

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Zoom bằng Option + cuộn | Có [playback] | Alt/Option + bánh xe | giống |
| Zoom bằng chụm ngón trên trackpad | Có [playback] | Có (trình duyệt báo là Ctrl + bánh xe) | giống |
| Vùng zoom dưới waveform, kéo hai đầu để zoom, kéo thân để cuộn | Có [playback] | Có | giống |
| Cuộn ngang bằng hai ngón | Có [playback] | Có; bánh xe dọc cũng cuộn ngang | giống |
| Bám theo kim khi phát; cuộn hoặc zoom tay thì tạm ngừng bám | Có [playback] | Có; bám lại khi kim về trong khung nhìn hoặc khi bấm Play | giống |
| Kéo dưới waveform để đổi chiều cao | Có [playback] | Có; từ 30 % đến 80 % chiều cao | giống |
| Nội dung thước | Không nêu | Timecode của track `HH:MM:SS:FF`, đã cộng offset | giả định |
| Bấm vào waveform để đưa kim tới | Không nêu | Có, bắt vào biên khung | giả định |
| Bấm đúp thước để vừa khít cả track | Không nêu | Có | giả định |
| Timeline Breakdown | Có, menu Tools, Cmd+T [playback] | Có, Mod+T; thay chỗ phần thông tin track | giống |
| Chế độ căn media (Cmd+L) | Có [tracks] | Có (kế hoạch 16): Media Line-Up, Ctrl+L (Cmd+L trên Mac) hay Tools › Media Line-Up (cả trong menu Tools trên macOS, ở đó mục có dấu chọn khi đang bật và ghi phím đang đặt, đổi theo Cài đặt); mỗi khe video một làn dưới dạng sóng, kéo thanh để đổi offset, bắt vào khung (Shift: 1 ms), Esc hủy, một bước undo, offset −3600..3600 s; Show Mode khóa việc kéo; từ kế hoạch 18 mỗi làn của Media 2, Media 3 vẽ dạng sóng của tiếng, có thanh âm lượng và nút **M** (tắt tiếng), mỗi thay đổi một bước undo | khác một phần |

## Thanh điều khiển phát

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Play/Pause | Có [playback] | Có | giống |
| Thanh vị trí kéo được | Có [playback] | Có | giống |
| Về đầu track | Có [playback] | Có | giống |
| Tới cuối track | Có [playback] | Nút, và phím `.` (đối xứng với `,`; gán lại được) | giống |
| "Loopback to Start Point on Pause": khi tạm dừng, kim về chỗ bắt đầu phát | Có, phím R; mặc định không nêu [playback] [cues] | Có, phím R; mặc định tắt | giả định |
| Vòng lặp A–B | Có [playback] | Có (kế hoạch 14): `[` đặt A, `]` đặt B ở đầu khung hình tại kim phát, `\` hay nút ở thanh dưới bật tắt; dải trên thước, kéo mép để dời. Nhảy B về A đúng mẫu, LTC, MTC, Art-Net nhảy theo. Mỗi track một vòng, chỉ trong phiên, không lưu vào file. Show Mode và Chase tắt và khóa vòng lặp | giả định |
| Âm lượng (chỉ nhạc, không đụng timecode) | Có [playback] | Có, thanh trượt OUT từ -60 dB (tắt) đến 0 dB; không đổi mức LTC | giống |
| Mức LTC và tắt tiếng LTC trên thanh dưới | Không nêu | Thanh trượt LTC từ -40 đến 0 dB (mặc định -18) và nút Mute LTC | giả định |
| Đồng hồ mức của các kênh ra | Không nêu trong các trang đã đọc | Có (kế hoạch 15, chưa thử máy thật): mức đỉnh từng kênh ra sau định tuyến, thang -60 đến 0 dBFS, vạch -18, -6, 0, giữ đỉnh 1,5 s, tụt 20 dB/s, đèn cắt ở 0 dBFS giữ tới khi nhấp. Thanh dưới có dải gọn cho khe 1; Settings > Audio Output có dải đủ kênh cho mỗi khe đang bật. Không có thiết bị thì vẽ mờ, ghi "No device". Không đo đầu vào, không LUFS | giả định |
| Hết track thì làm gì | Không nêu | Ba lựa chọn: dừng, phát track kế không hụt, hoặc chuyển sang track kế rồi chờ; đặt chung hoặc riêng từng track; mặc định dừng | giả định |
| Show Mode: khóa mọi thao tác sửa khi chạy show | Không nêu (tài liệu công khai của họ không có chế độ này) | Nút khóa trên thanh dưới; còn phát, tìm vị trí, đi tới cue, đổi track, lưu; tắt hoặc thoát khi đang phát thì hỏi; mặc định tắt, không lưu | khác có chủ ý |
| Thời gian đã qua và còn lại | Không nêu bằng lời | Có, `m:ss` | giả định |

## Đồng hồ timecode

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Đồng hồ lớn hiện timecode hiện tại | Có trong hình minh họa [home] | Có | giống |
| Nhãn frame rate | Không nêu | `30 FPS`, `29.97 DF` | giả định |
| Đếm ngược tới cue kế và từ cue trước | Có, là tùy chọn [cues] | Có, Settings > Cues; mặc định bật | giả định |
| Kim thứ hai theo timecode vào | Có [home] | Có: thước vẽ kim thứ hai và đồng hồ có dòng IN, ở cả Follow (mặc định) và Chase; chưa thử với thiết bị thật | giống |
| Nguồn timecode vào: LTC từ đầu vào âm thanh (thiết bị, kênh), MIDI Timecode (cổng), Art-Net timecode (stream 0 đến 255, để trống là mọi stream); mặc định Tắt | Có [timecode] | Có: cùng ba nguồn, một nguồn mỗi lần; Art-Net dùng cổng 6454 không chia sẻ, cổng bận thì báo; thêm cổng MIDI vào ảo `Cuebo In` trên macOS và Linux; chưa thử với thiết bị thật | giống |
| Vào và ra bật cùng lúc, chuyển tiếp đồng hồ | Có [timecode] | Có: ra luôn tạo từ vị trí của Cuebo, nên làm cầu nối được; không dùng chung một cổng MIDI cho vào và ra | giống |
| Frame rate của track phải trùng máy gửi | Có [timecode] | Có: khác thì vẫn chạy theo và báo, không tự đổi rate | giống |
| Phát nhạc theo timecode vào, mất tín hiệu, nhảy timecode, đổi track theo timecode | Không nêu | Có, giả định: Chase là lựa chọn của người dùng; lệch quá 2 khung thì nhảy lại, không đổi tốc độ nhạc; mất tín hiệu thì chạy đà 10 khung (0 đến 250) rồi dừng; không tự đổi track | giả định |

## OSC

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Cột OSC và COMMAND trong bảng cue, tùy chọn | Có [cues] [osc] | Có, tắt sẵn; OSC là một thông điệp, COMMAND là chữ tự do cho bàn nhận | giống |
| Cuebo chạy COMMAND | Không: là chữ cho bàn nhận [osc] | Không; đi theo file CSV và dùng được qua `{Command}` | giống |
| Thông điệp OSC mặc định theo loại cue, ô của cue thay thế khi không trống | Có [osc] | Có: dòng "OSC mặc định" của loại cue, hiện mờ trong ô OSC rỗng | giống |
| Chỗ giữ chỗ trong thông điệp: CueID, CueType, CueLabel, Command, Note, PositionSeconds, PositionHHMMSSFF, Fade, OutFade | Có, không phân biệt hoa thường [osc] | Có; chữ thành một tham số chuỗi, trong địa chỉ thì khoảng trắng và dấu nháy thành `_`, số luôn là float, thiếu fade là `0.0` | giả định |
| Số đích OSC ra | Năm kết nối [osc] | Tối đa 5 đích có tên (tên, địa chỉ IPv4, cổng, giao diện mạng, offset ms); `[tên]` đầu thông điệp chọn đích | giống |
| Cue gửi thông điệp khi nhạc tới | Có [osc] | Có, đúng lúc nghe thấy; tua vượt qua thì không gửi, tua lùi từ nửa giây trở lên thì gửi lại | giả định |
| Gửi OSC | Không nêu | Tắt sẵn, nằm trong cài đặt của máy; mở dự án có OSC lúc bật thì báo đích | giả định |
| Lệnh OSC vào | Có, tiền tố `/cuepoints/`, các nhóm transport, cue, track, volume, loop, recording, label, system [osc] | Tiền tố `/cuebo/`, các nhóm transport, cue, track và chase, và vòng lặp A–B: `/cuebo/abloop` (không tham số là bật tắt, `0`/`1` là đặt) và `/cuebo/abloop/set a b` (giây, đặt rồi bật), bị bỏ qua trong Show Mode và lúc Chase; volume (`set`, `adjust`, thang 0–255 đều theo dB, luật Cuebo tự chọn), label (`show`, `hide`, bật tắt Notes Overlay), system (`ping`, `version`, trả lời về địa chỉ và cổng nguồn) và `/cuebo/project/save` (lưu dự án đã có file); không có recording | khác có chủ ý |
| Phản hồi trạng thái qua OSC | Không nêu | Bốn tin tới mọi đích khi đánh dấu **Gửi trạng thái** (tắt sẵn) và **Gửi OSC** đang bật: `/cuebo/abloop/state` (int bật/tắt, float A, float B, giây), `/cuebo/transport/state`, `/cuebo/volume/state` và `/cuebo/chase/state`; mỗi tin gửi khi nó đổi, tối đa một tin mỗi 100 ms cho mỗi địa chỉ; cả bộ gửi lại một lần khi đánh dấu **Gửi trạng thái**, bật **Gửi OSC**, mở đích mới hay đổi đích (địa chỉ, cổng, giao diện; chỉ đổi offset thì không), bỏ **Tắt OSC**, hay thử lại một đích lỗi; không bao giờ về máy gửi lệnh | giả định |
| Nghe lệnh | Không nêu | Tắt sẵn; lúc đầu chỉ 127.0.0.1, cổng 8000, danh sách máy được phép, tối đa 50 lệnh mỗi giây mỗi địa chỉ | giả định |
| Giao thức và phản hồi | Không nêu | Chỉ UDP; chỉ `ping` và `version` được trả lời, thẳng từ cổng nghe về địa chỉ và cổng nguồn của câu hỏi, không xét Gửi OSC hay Tắt OSC; mỗi gói một câu trả lời; `version` kèm tham số bị bỏ | giả định |
| Trạng thái trong bản dựng | | Có trong code (kế hoạch 11): giao diện, lõi gửi theo lúc nghe thấy, vỏ nghe lệnh; chưa thử với bàn thật | giống |

## Phím tắt trong phạm vi

| Hành động | CuePoints [keys] | Cuebo | Trạng thái |
|---|---|---|---|
| Play/Pause | Space | Space | giống |
| Lùi, tiến kim | ← →; Shift; Cmd | ← →; Shift; Cmd/Ctrl | giống |
| Bước nhảy mặc định | Không nêu; ví dụ 1 khung, 10 khung, 5 giây | 1 khung, 10 khung, 5 giây | giả định |
| Về đầu track | `,` ("về đầu track"; không nói về pre-roll) | `,` về đầu pre-roll | giả định |
| Track trước, kế | `<` `>` | `<` `>` | giống |
| Bật/tắt quay về điểm bắt đầu | R | R | giống |
| New Track, Open, Save, Save As | Cmd+N, O, S, Shift+S | giống, Cmd thành Ctrl ngoài macOS | giống |
| Sửa track | Cmd+E | Cmd/Ctrl+E | giống |
| Settings | Cmd+, | Cmd/Ctrl+, | giống |
| Undo, Redo | Cmd+Z, Cmd+Shift+Z | giống; thêm Ctrl+Y ngoài macOS | giống |
| Giữ Option khi lùi/tiến để dời cả cue đang chọn | Có | Alt/Option + mũi tên, cùng ba cỡ bước; ngoài macOS bước lớn là Ctrl+Shift + mũi tên, vì Ctrl+Alt là AltGr trên nhiều bàn phím | khác có chủ ý |
| Gán lại phím | Nhóm phát và cue gán lại được; nhóm Cmd cố định | Gán lại được trong Settings > Shortcuts; nhóm Mod, Delete và Backspace cố định | giống |
| Import bằng OCR (Cmd+Shift+O) | Có | Không làm | khác có chủ ý |

## Cài đặt

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Tracks: frame rate mặc định cho track mới | Có, 30 FPS [tracks] | Có, 30 | giống |
| Tracks: pre-roll mặc định | Không nêu | Có, 0 giây | khác có chủ ý |
| Tracks: cách hiện số và tên track | Có [tracks] | Cùng ba lựa chọn; mặc định số và tên | giả định |
| Tracks: về đầu khi đổi track (On/Off) | Có; mặc định không nêu, họ gợi ý On [tracks] | Có; mặc định bật | giả định |
| Tracks: ẩn/hiện loại cue theo track hay theo dự án | Có [tracks] [cues] | Có (kế hoạch 16): dự án mới ẩn/hiện theo track, file trước phiên bản 7 mở ở chế độ cả dự án; **Cue Type Visibility Per Track** trong menu loại cue chuyển chế độ, **Reset Type Visibility to Used Types** cho mỗi track chỉ hiện các loại nó có cue; **⋯ › Chép ẩn/hiện loại cue sang mọi track** chép cách ẩn/hiện của track đang chọn sang mọi track, một bước undo, không có phím. CuePoints không nói đích chép; Cuebo chép sang mọi track | giả định |
| Mục CuePoints, Shortcuts | Có [cues] [keys] | Mục Cues và Shortcuts | giống |
| Mục Audio Output, Timecode | Có [timecode] | Có: Audio Output chọn thiết bị và gán từng kênh (Mute, Track Audio Left, Right, Mono, LTC); Timecode có LTC, MTC, Art-Net | giống |
| Mất thiết bị âm thanh rồi cắm lại | Khe hiện *Not connected* và giữ định tuyến; cắm lại thì khe tự chạy tiếp. Không nói transport làm gì trong lúc mất [audio-output] | Kế hoạch 22 (có trong code, chưa thử máy thật): mọi khe tự mở lại khi cắm lại, không cần bấm gì; cài đặt và định tuyến không đổi. Khe 1 mất khi đang phát thì phát dừng ở chỗ đó, khe 1 ghi *Chưa kết nối · đang chờ tên* và thanh dưới ghi *Thiết bị âm thanh đã ngắt: cắm lại rồi bấm Phát*; cắm lại thì thiết bị được mở ở chỗ đã dừng, nhưng không tự phát tiếp. Tìm lại theo tên mỗi giây, đúng tên trước rồi tên gốc nếu chỉ có một và không khe nào khác dùng hay chờ nó. Mặc định của hệ điều hành đổi thì mở thiết bị mới ngay, phát dừng. Thiết bị vào LTC của timecode vào (có tên) cũng tự mở lại, đúng kênh cũ, cả khi trở lại dưới nhãn khác. Không có thông báo đã kết nối lại; mỗi lần đổi trạng thái vỏ ghi một dòng log tiếng Anh vào `cuebo.log`, trên mọi hệ (mở thư mục bằng **Công cụ > Mở thư mục log**). Chưa có trong code: kim phát chạy tiếp khi mất khe 1 (timecode, cue và OSC vẫn đi, chỉ nhạc khe 1 im; cắm lại thì nhạc vào lại đúng chỗ, fade-in 5 ms) <!-- KH22 --> | giả định |
| Nhiều thiết bị âm thanh cùng lúc | Tối đa 3 khe thiết bị; mỗi khe có thiết bị, bảng kênh và nút bật/tắt riêng; trên macOS dùng Aggregate Device (Audio MIDI Setup). Không nói về độ trôi hay độ trễ [audio-output] | Kế hoạch 12 và 20: ba khe (chưa thử máy thật), mỗi khe có thiết bị, bảng kênh và nút bật/tắt. Khe 2 và 3 có công tắc **Phát nhạc** (tắt sẵn): tắt thì chỉ có Tắt và LTC; bật thì chọn được đủ năm nguồn và hiện lại các kênh đã lưu (chưa lưu thì Tắt), và khe phát bản nhạc của khe 1, được kéo vài trăm phần triệu để theo đồng hồ khe 1 (khe 1 không đổi). Mỗi khe có **Độ trễ khe N (ms)** (trước là Độ trễ LTC khe N (ms)) −250 đến 250 ms, dời cả nhạc lẫn LTC; khe phát nhạc chậm hơn khe 1 thì mọi đầu ra trễ thêm D (tối đa 500 ms). Thiết bị tổng hợp của hệ điều hành vẫn dùng được như cách khác (chưa thử máy thật) | khác một phần: nhạc ở khe 2 và 3 phải bật riêng; bù trôi và độ trễ từng khe là Cuebo tự chọn |
| ASIO | Không nêu | Chưa có trên Windows | về sau |
| Language | Không có | English, Tiếng Việt | khác có chủ ý |
