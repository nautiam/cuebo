# Đối chiếu với CuePoints V2: cue, loại cue, nhập/xuất, sao lưu

Phạm vi: các màn hình của kế hoạch 4 (`docs/superpowers/plans/2026-12-15-cues-and-exchange.md`). Nguồn là tài liệu công khai của CuePoints, đọc ngày 2026-12-15, mô tả lại bằng lời của dự án. "Không nêu" nghĩa là các trang đã đọc không nói tới.

Cột "Cuebo" là hành vi kế hoạch 4 sẽ xây. Trạng thái: `giống`, `khác có chủ ý`, `giả định` (họ không nêu, Cuebo tự chọn; ghi ở `docs/known-differences.md`), `về sau`. Task 1 của kế hoạch soát lại bảng này với các trang nguồn; task cuối cập nhật theo cái đã xây thật.

Nguồn:

- [cues]: https://cuepoints.com/docs/cues
- [keys]: https://cuepoints.com/docs/keyboard-shortcuts
- [settings]: https://cuepoints.com/docs/settings
- [templates]: https://cuepoints.com/docs/templates
- [import]: https://cuepoints.com/docs/importing
- [export]: https://cuepoints.com/docs/exporting
- [backup]: https://cuepoints.com/docs/backup
- [playback]: https://cuepoints.com/docs/playback
- [tracks]: https://cuepoints.com/docs/tracks-media

Chưa đọc: audio-output, osc, recording, collaboration, licences. Đọc khi làm kế hoạch có tính năng tương ứng.

## Loại cue

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Thả cue bằng cách bấm vào loại | Có [cues] | Có, tại kim phát, trên track đang chọn | giống |
| Thả cue bằng phím 1–0 cho mười loại đang hiện đầu tiên | Có [cues] [keys] | Có | giống |
| Alt/Option-bấm một loại để solo; bấm tiếp để thêm, bớt | Có [cues] | Có | giống |
| Trong solo: loại không solo bị làm mờ, cue của chúng biến khỏi waveform và bảng, bấm vào loại mờ không làm gì | Có [cues] | Có; phím số của loại mờ cũng không làm gì | giống |
| Nút S để thoát solo; Alt-bấm S để bỏ hết lựa chọn mà vẫn ở solo; Alt-bấm loại solo cuối cùng thì thoát | Có [cues] | Có | giống |
| Solo không được lưu; tự thoát khi đổi track hoặc mở trình sửa loại cue | Có [cues] | Có | giống |
| Menu ba chấm: sắp xếp, ẩn/hiện, khóa, thêm loại | Có [cues] | Menu có New Type và Edit Cue Types…; sắp xếp, ẩn/hiện, khóa, đổi tên, màu, xóa nằm trong hộp thoại Cue Types | khác có chủ ý |
| Mỗi loại có tên, màu | Có [cues] | Có | giống |
| Dự án mới có sẵn vài loại chung | Có; tên và số lượng không nêu [cues] | Bảy loại: Lighting, Sound, Video, Pyro, Choreo, Notes, Standby | giả định |
| Loại bị ẩn | Không hiện trên waveform và bảng [cues] | Như vậy; nhãn loại cũng rời thanh loại cue, phím số nhảy qua nó | giả định |
| Loại bị khóa | Khóa cho người đang dùng, không cho cả nhóm [cues] | Khóa lưu trong dự án; cue của loại khóa không dời, sửa, xóa được và không thả thêm được | khác có chủ ý |
| Xóa một loại | Không nêu | Xóa cả cue của nó, có hỏi kèm số cue | giả định |
| Tên loại trùng nhau | Không nêu | Không cho trùng (không phân biệt hoa thường) | giả định |
| Ẩn/hiện loại theo từng track | Có, là cài đặt [tracks] [cues] | Chỉ theo dự án | về sau |
| Quyền theo người dùng trên dự án chia sẻ | Có [cues] | Không có tài khoản | khác có chủ ý |

## Cue trên waveform

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Kéo để dời | Có [cues] | Có, bắt vào khung | giống |
| Kim phát đi theo khi kéo cue: theo cài đặt; giữ Control để đảo lại | Có [cues] [keys] | Có; mặc định tắt | giống |
| Alt/Option-kéo để sao chép | Có [cues] | Có | giống |
| Chọn nhiều: Cmd-bấm; chọn dải: Shift-bấm | Có [keys] | Có | giống |
| Hình dạng ghim | Không nêu | Ghim màu của loại và một vạch dọc; tam giác mờ cho thời gian fade | giả định |
| Xóa cue bằng phím | Không nêu | Delete và Backspace xóa cue đang chọn | giả định |
| Bấm đúp vào cue | Không nêu | Mở ô nhãn để sửa | giả định |
| Bấm vào chỗ trống trên waveform | Không nêu | Dời kim phát và bỏ chọn cue | giả định |
| Hai cue cùng loại trên cùng một khung | Không nêu | Thả lần hai thì chọn cue đã có, không thêm cue mới | giả định |
| Thả cue khi kim phát ở trong pre-roll | Không nêu | Cue nằm ở khung đầu của nhạc | giả định |
| Cue nối tiếp (TRIGGER, TRIGDELAY) | Có [cues] | Chưa có | về sau |

## Bảng cue

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Cột luôn hiện: TIME, CUE TYPE (theo màu loại), LABEL (giãn theo chỗ trống) | Có [cues] | Có | giống |
| Cột tùy chọn: CUE (số cue, cho thập phân, đứng đầu), FADE, NOTE | Có [cues] | Có | giống |
| Cột OSC, COMMAND, TRIGGER/TRIGDELAY | Có [cues] | Chưa có | về sau |
| Bật/tắt và kéo sắp xếp cột trong Settings; Reset order, Reset widths | Có [settings] | Có | giống |
| Cột nào hiện mặc định | Không nêu | FADE hiện; CUE và NOTE ẩn | giả định |
| Kéo mép cột để đổi độ rộng, giữ qua các track | Có [cues] | Có, lưu trong cài đặt | giống |
| Bấm vào TIME để đưa kim phát tới cue | Có [cues] | Có | giống |
| Tự cuộn để cue đang phát luôn trong tầm nhìn | Có, là cài đặt, có lựa chọn "trừ khi giữ Control" [cues] [settings] | Có, bật/tắt; mặc định bật | giả định |
| Cách tô cue đang phát | Không nêu | Dòng của cue gần nhất ở tại hoặc trước kim phát được tô sáng | giả định |
| Enter áp dụng, Esc hủy, Tab và mũi tên di chuyển giữa các ô | Có [keys] | Có; trong ô chữ, mũi tên trái phải là của con trỏ chữ | giống |
| Cắt, sao chép, dán | Có [keys] | Có | giống |
| Cue dán nằm ở đâu | Không nêu | Cue sớm nhất nằm tại kim phát, các cue khác giữ khoảng cách; cue vượt cuối track bị bỏ và có báo | giả định |
| Gõ `10+1` vào ô số cue để đánh số lại từ dòng đó | Có [cues] | Có; đánh cho các dòng cùng loại từ dòng đó trở xuống, hoặc cho vùng đang chọn | giả định |
| Đánh số liên tiếp cho vùng chọn (bấm phải) | Có [cues] | Gõ `10+1` khi đang chọn nhiều dòng | khác có chủ ý |
| Gõ `+` vào ô fade: fade tới cue kế; `1/2`: lên 1 giây, xuống 2 giây | Có [cues] | Có; "cue kế" là cue kế cùng loại; nhận cả dấu phẩy thập phân | giống |
| Số cue của cue mới | Không nêu | Để trống | giả định |
| Sửa TIME bằng cách gõ | Không nêu | Không; dời bằng kéo, S hoặc Option + mũi tên | giả định |
| Chiều cao dòng (cài đặt, khuyên Medium) | Có [settings] | Small, Medium, Large; mặc định Medium | giống |
| Sắp xếp | Không nêu | Luôn theo thời gian | giả định |

## Đồng hồ, cue kế, vùng dưới waveform

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Đếm tới cue kế và từ cue trước, là cài đặt | Có; vị trí, định dạng, mặc định không nêu [cues] [playback] | Cạnh đồng hồ: `1.1s` tới cue kế, `-2.1s` từ cue trước; mặc định bật | giả định |
| Nhãn cue kế và đếm ngược cỡ lớn ở vùng dưới waveform | Không có (ở họ là vùng video) | Có | khác có chủ ý |
| Timeline Breakdown: mỗi loại cue một hàng, bật tắt bằng Cmd+T | Có [playback] | Có, ở vùng dưới waveform; mặc định tắt | giống |
| Kéo dưới waveform để đổi chiều cao | Có, chỉ đổi hiển thị [playback] | Có | giống |
| Go to Cue (Cmd+G): gõ số cue rồi Enter | Có [playback] | Có; không thấy thì báo | giống |

## Phím tắt của kế hoạch này

| Hành động | CuePoints [keys] | Cuebo | Trạng thái |
|---|---|---|---|
| Cue trước, cue kế | ↑ ↓ | ↑ ↓; kim phát tới cue đó và cue đó được chọn | giống |
| Bắt cue đang chọn vào kim phát | S | S; chọn nhiều thì cue sớm nhất tới kim phát, các cue khác giữ khoảng cách | giả định |
| Đặt nhãn cue hiện tại | L | L; "hiện tại" là cue đang chọn nếu chỉ chọn một, không thì cue tại hoặc trước kim phát | giả định |
| Đặt fade cue hiện tại | F | F, cùng quy tắc | giả định |
| Giữ Option khi lùi/tiến để dời cả cue đang chọn | Có | Alt/Option + mũi tên, cùng ba cỡ bước | giống |
| Bước lùi/tiến: nhỏ, vừa, lớn; đơn vị khung hoặc giây, đặt trong Settings > Shortcuts | Có; gợi ý 1 khung, 10 khung, 5 giây | Có; mặc định đúng gợi ý | giống |
| Gán lại phím nhóm phát và cue: bấm vào hành động rồi bấm phím; Delete để gỡ | Có | Có | giống |
| Nhóm Cmd cố định | Có | Có | giống |
| Tự gán phím số cho mười loại đang hiện đầu tiên (bật tắt được; tắt thì gán tay cho từng loại) | Có | Luôn theo vị trí: mười hành động "thả loại thứ N", gán lại phím được | khác có chủ ý |
| Cắt, sao chép, dán, chọn tất cả | Cmd+X, C, V, A | giống, Cmd thành Ctrl ngoài macOS | giống |
| Import từ file, Export | Cmd+Shift+I, Cmd+Shift+E | giống | giống |
| Go to Cue, Timeline Breakdown | Cmd+G, Cmd+T | giống | giống |
| Bật/tắt đặt nhãn khi tạo cue, tạm dừng khi đặt nhãn | Cmd+Option+L, Cmd+Option+P | giống, Option thành Alt | giống |
| Audio Output | Cmd+Shift+, | Chưa có | chờ lõi phát |
| Chế độ căn media | Cmd+L | Chưa có | về sau |

## Cài đặt

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Không có nút Save; Restore Defaults chỉ đặt lại mục đang xem | Có [settings] | Có | giống |
| Mục Cues: đặt nhãn khi tạo cue | Có; mặc định không nêu [cues] | Có; mặc định tắt | giả định |
| Mục Cues: khi đặt nhãn thì phát tiếp hay tạm dừng | Có; mặc định không nêu [cues] | Có; mặc định phát tiếp | giả định |
| Mục Cues: fade mặc định (giây) | Có; mặc định không nêu [cues] | Có; mặc định để trống | giả định |
| Mục Cues: đếm tới cue kế và từ cue trước | Có [cues] | Có; mặc định bật | giả định |
| Mục Cues: quay về điểm bắt đầu khi dừng | Có [cues] | Có (cùng công tắc với phím R) | giống |
| Mục Cues: tự cuộn bảng cue | Có [cues] | Có; mặc định bật | giả định |
| Mục Cues: kim phát đi theo khi dời cue | Có [cues] | Có; mặc định tắt | giả định |
| Mục Cues: chiều cao dòng, trình sửa cột | Có [settings] | Có | giống |
| Mục Tracks: cách hiện số track | Có; chỉ nêu một ví dụ "1. tên" [tracks] | Số và tên (mặc định), hoặc chỉ tên | giả định |
| Mục Tracks: về đầu khi đổi track | Có; tắt thì giữ nguyên vị trí thời gian; mặc định không nêu [tracks] | Có; mặc định bật | giả định |
| Mục Backup: tự sao lưu, chu kỳ, số bản giữ, thư mục, nút thử sao lưu | Có; tự sao lưu bật sẵn, các số mặc định không nêu [backup] | Có; 5 phút, 20 bản cho mỗi dự án | giả định |
| Mục Backup: gửi báo cáo lỗi ẩn danh | Có [backup] | Không có; Cuebo không gọi mạng | khác có chủ ý |
| Mục Shortcuts | Có [keys] | Có | giống |

## Track (phần kế hoạch 3 để lại)

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Nhân đôi track | Bấm phải [tracks] | Nút trong hộp thoại track; chép cả cue | khác có chủ ý |
| Edit All Tracks: đi lần lượt từng track | Có [tracks] | Nút track trước, track sau trong hộp thoại track | khác có chủ ý |
| Tới cuối track | Nút; phím không nêu [playback] | Nút, không có phím | giống |

## Template

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Template là một bộ loại cue: tên, màu, thứ tự | Có [templates] | Có | giống |
| Lưu bằng File > Save Template…, đặt tên | Có [templates] | Save Template… trong menu dự án | giống |
| Nơi lưu | Thư mục Templates trong Documents của ứng dụng [templates] | `Documents/Cuebo/Templates`, file `.cuebo-template` | giống |
| Chọn template khi tạo dự án, ở màn hình khởi động | Có [templates] | Có | giống |
| Nạp template vào dự án đang mở thì cộng thêm, không thay thế | Có [templates] | Có; loại trùng tên với loại đã có thì bỏ qua | giả định |
| Xóa template | Không nêu | Xóa file trong thư mục | giả định |
| Template có sẵn | Không nêu | Không có | giả định |

## Nhập

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Nhập vào track đang chọn | Có [import] | Có | giống |
| File CSV và TAB | Có, hai lệnh riêng [import] | Một lệnh; tự nhận dấu phẩy, chấm phẩy hay tab | khác có chủ ý |
| Bước ghép cột: timecode, tên cue, số cue, fade | Có [import] | Có, thêm ghi chú và loại cue | giống |
| Dòng tiêu đề | Không nêu | Tự đoán, có ô tích để sửa | giả định |
| Dạng thời gian | Không nêu ngoài timecode | Timecode `HH:MM:SS:FF` hoặc giây thập phân tính từ đầu track | giả định |
| Timecode trong file đã gồm offset; chỉ cue nằm trong khoảng timecode của track mới vào | Có [import] | Có; báo số dòng bị bỏ và lý do | giống |
| Loại của cue nhập vào | Không nêu | Theo cột loại nếu có ghép (tên chưa có thì tạo loại mới), không thì theo loại người dùng chọn | giả định |
| Cue trùng | Không nêu | Giữ nguyên, không lọc | giả định |
| Nhập XML của MA2, MA3, Hog 4 | Có [import] | Chưa có | về sau |
| Nhập bằng OCR từ video | Có [import] | Không làm | khác có chủ ý |

## Xuất

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Hộp thoại ba phần: loại cue, track (có Select All), tùy chọn theo định dạng | Có [export] | Có | giống |
| Một file cho mỗi track, hoặc một file chung | Có [export] | Có | giống |
| Chọn thư mục đích | Có [export] | Một file: hộp thoại lưu; mỗi track một file: chọn thư mục | giống |
| Thời gian đã cộng offset của track | Có [export] | Có | giống |
| CSV và TAB chung | Có; cột, dòng tiêu đề, bảng mã không nêu [export] | UTF-8, có dòng tiêu đề, cột Track, Time, Cue, Type, Label, Fade, Note; CSV có BOM để Excel đọc đúng tiếng Việt | giả định |
| Xuất sang bàn điều khiển và phần mềm khác | Có, nhiều định dạng [export] | Chưa có | về sau |
| Xuất file âm thanh kèm LTC | Có [import] | Chưa có | về sau |

## Sao lưu

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Tự sao lưu bật sẵn | Có [backup] | Có | giống |
| Tên bản sao lưu theo ngày giờ tạo | Có [backup] | `<tên dự án> YYYY-MM-DD HH.MM.SS.cuebo` | giống |
| Thư mục mặc định cạnh dữ liệu riêng của ứng dụng; chọn được thư mục khác | Có [backup] | Thư mục `Backups` trong thư mục dữ liệu của ứng dụng; chọn được thư mục khác | giống |
| Khôi phục: mở bản sao lưu bằng Open, nên lưu ra tên mới trước | Có [backup] | Mở bằng Open; Cuebo mở nó như một dự án chưa lưu nên Save luôn hỏi tên mới | khác có chủ ý |
| Chỉ sao lưu khi có thay đổi | Không nêu | Có | giả định |
| Số bản giữ tính theo đâu | Không nêu | Theo từng tên dự án | giả định |
