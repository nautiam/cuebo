# Đối chiếu với CuePoints V2: cue, loại cue, nhập/xuất, sao lưu

Phạm vi: các màn hình của kế hoạch 4 (`docs/superpowers/plans/2026-12-15-cues-and-exchange.md`), cập nhật cho cue nối tiếp, xuất file âm thanh và marker Reaper (kế hoạch 7) và xuất ChamSys MagicQ (kế hoạch 8). Nguồn là tài liệu công khai của CuePoints, đọc ngày 2026-12-15, mô tả lại bằng lời của dự án. "Không nêu" nghĩa là các trang đã đọc không nói tới.

Cột "Cuebo" là hành vi đã xây ở kế hoạch 4 (soát lại theo bản đã xây ngày 2026-12-16, Task 18). Trạng thái: `giống`, `khác có chủ ý`, `giả định` (họ không nêu, Cuebo tự chọn; ghi ở `docs/known-differences.md`), `về sau`. Bảng đã được soát lại với chín trang nguồn ngày 2026-12-15 (112 dòng; các chỗ lệch đã sửa, ba giá trị mặc định đổi theo tài liệu của họ). Các dòng khớp với cái đã xây; chỗ còn phải thử trên Windows, macOS và bản desktop Linux nằm ở `docs/roadmap.md`, mục câu hỏi còn mở.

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
- [chamsys]: https://docs.cuepoints.com/chamsys (chỉ phần bố cục cửa sổ xuất, theo ghi chép trong `chamsys-research.md` mục 5; trang nhắc tới một trang "AVO & Reaper" riêng, chưa đọc)

Chưa đọc: recording, collaboration, licences. Đọc khi làm kế hoạch có tính năng tương ứng. Các trang audio-output (kế hoạch 12), notes-overlay và release-notes (kế hoạch 13) đã đọc, và tài liệu OSC (kế hoạch 11) cũng vậy; chúng nằm trong danh sách nguồn của `docs/parity/vo-ung-dung.md`, vì bảng này không có dòng nào dựa vào chúng.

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
| Loại bị ẩn | Loại ẩn/hiện được; trang không nói cue của loại ẩn đi đâu [cues]. Ẩn một loại thì phím số của các loại sau dồn lên [keys] | Cue của loại ẩn rời waveform và bảng, nhãn loại rời thanh loại cue; phím số dồn lên | giả định |
| Loại bị khóa | Khóa để tránh sửa nhầm, cho người đang dùng chứ không cho cả nhóm; không liệt kê thao tác nào bị chặn [cues] | Khóa lưu trong dự án; cue của loại khóa không dời, sửa, xóa được và không thả thêm được | khác có chủ ý |
| Xóa một loại | Không nêu | Xóa cả cue của nó, có hỏi kèm số cue; loại đang khóa thì không xóa được, phải mở khóa trước | giả định |
| Tên loại trùng nhau | Có thể trùng: nạp template có loại đã có thì dự án có cả hai bộ, người dùng tự xóa bớt [templates] | Không cho trùng (không phân biệt hoa thường): nhập, xuất và dán cue nhận loại theo tên | khác có chủ ý |
| Thuộc tính thứ ba của loại, ngoài tên và màu | Có nhắc tới, không giải thích [cues] | Không có | về sau |
| Ẩn/hiện loại theo từng track | Có, là cài đặt, được khuyên dùng; kèm lệnh đặt lại mỗi track về các loại nó đang dùng và chép cách ẩn/hiện giữa các track [tracks] [cues] | Có (kế hoạch 16): dự án mới ẩn/hiện theo track, file trước phiên bản 7 mở ở chế độ cả dự án; mục **Cue Type Visibility Per Track** trong menu loại cue chuyển chế độ, **Reset Type Visibility to Used Types** cho mỗi track chỉ hiện các loại nó có cue; phím 1–0 theo track đang chọn; **Copy Type Visibility to All Tracks** chép cách ẩn/hiện của track đang chọn sang mọi track. CuePoints không nói đích chép; Cuebo chép sang mọi track | giả định |
| Quyền theo người dùng trên dự án chia sẻ | Có [cues] | Không có tài khoản | khác có chủ ý |

## Cue trên waveform

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Kéo để dời | Có [cues] | Có, bắt vào khung | giống |
| Kim phát đi theo khi kéo cue: theo cài đặt; giữ Control để đảo lại | Có; bình thường kim phát đi theo [cues] [keys] | Có; mặc định bật | giống |
| Alt/Option-kéo để sao chép | Có [cues] | Có | giống |
| Chọn nhiều: Cmd-bấm; chọn dải: Shift-bấm | Có [keys] | Có | giống |
| Hình dạng ghim | Không nêu | Ghim màu của loại và một vạch dọc; tam giác mờ cho thời gian fade | giả định |
| Xóa cue bằng phím | Không nêu | Delete và Backspace xóa cue đang chọn | giả định |
| Bấm đúp vào cue | Không nêu | Mở ô nhãn để sửa | giả định |
| Bấm vào chỗ trống trên waveform | Không nêu | Dời kim phát và bỏ chọn cue | giả định |
| Hai cue cùng loại trên cùng một khung | Không nêu | Thả lần hai thì chọn cue đã có, không thêm cue mới | giả định |
| Thả cue khi kim phát ở trong pre-roll | Không nêu | Cue nằm ở khung đầu của nhạc | giả định |
| Cue nối tiếp (TRIGGER, TRIGDELAY): một cue có thể là TC, F/O With hoặc F/O After | Có [cues] | Có; vị trí tính theo cue liền trước cùng track và cùng loại, và đi theo khi cue đó dời | giống |
| F/O After chờ hết fade của cue neo rồi mới cộng độ trễ | Có [cues] | Có; lấy fade dài hơn trong fade lên và fade xuống, fade tới cue kế (`+`) tính là không có | giống |
| Cue nối tiếp không vượt cue kế cùng loại; xóa cue neo thì thành cue TC; cue đầu tiên của loại chỉ có TC | Không nêu | Có; vị trí cách cue neo ít nhất một khung và dừng một khung trước cue kế không phải cue nối tiếp; các trường hợp tự chọn khác ở `docs/known-differences.md` | giả định |
| Vạch nối từ cue nối tiếp tới cue neo trên waveform | Không nêu | Có, cùng màu loại cue | giả định |

## Bảng cue

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Cột luôn hiện: TIME, CUE TYPE (theo màu loại), LABEL (giãn theo chỗ trống) | Có [cues] | Có | giống |
| Cột tùy chọn: CUE (số cue, cho thập phân, đứng đầu), FADE, NOTE | Có [cues] | Có | giống |
| Cột OSC, COMMAND | Có [cues] | Có trên giao diện, tắt sẵn; gửi và nghe còn chờ lõi (kế hoạch 11); xem phần OSC của `vo-ung-dung.md` | giống |
| Cột TRIGGER, TRIGDELAY | Có [cues] | Có; một công tắc trong Settings > Cues bật cả hai, tắt sẵn; ô TRIGDELAY của cue TC để trống và Tab đi qua | giống |
| Bật/tắt và kéo sắp xếp cột trong Settings; Reset order, Reset widths (mỗi nút không đụng tới thứ kia, cũng không đụng việc ẩn/hiện) | Có [cues] | Có; sắp xếp bằng nút lên xuống | giống |
| Bật tắt nhanh cột CUE và FADE từ menu Tools | Có [cues] | Không; bật tắt trong Settings > Cues | khác có chủ ý |
| Cột nào hiện mặc định | Không nêu; trang nói đa số người dùng để CUE, FADE và NOTE, thứ tự gốc là FADE rồi NOTE [cues] | CUE, FADE, NOTE đều hiện, theo thứ tự đó | giả định |
| Kéo mép cột để đổi độ rộng, giữ qua các track | Có [cues] | Có, lưu trong cài đặt | giống |
| Bấm vào TIME để đưa kim phát tới cue | Có [cues] | Có | giống |
| Tự cuộn để cue đang phát luôn trong tầm nhìn | Có, là cài đặt, có lựa chọn "trừ khi giữ Control" [cues] | Có, bật/tắt; mặc định bật | giả định |
| Cách tô cue đang phát | Không nêu | Dòng của cue gần nhất ở tại hoặc trước kim phát được tô sáng | giả định |
| Enter áp dụng, Esc hủy; Tab và mũi tên lên xuống di chuyển giữa các ô | Có [keys] | Có; mũi tên trái phải là của con trỏ chữ | giống |
| Ô đặt tên lúc tạo cue: Enter giữ tên, Esc hủy | Có; không nói Esc có bỏ luôn cue không [cues] | Esc chỉ bỏ tên đang gõ, cue vẫn còn | giả định |
| Cắt, sao chép, dán | Có [keys] | Có | giống |
| Cue dán nằm ở đâu | Không nêu | Cue sớm nhất nằm tại kim phát, các cue khác giữ khoảng cách; cue vượt cuối track bị bỏ và có báo | giả định |
| Gõ `10+1` vào ô số cue để đánh số lại từ dòng đó | Có [cues] | Có; đánh cho các dòng cùng loại từ dòng đó trở xuống, hoặc cho vùng đang chọn | giả định |
| Đánh số liên tiếp cho vùng chọn (bấm phải) | Có [cues] | Gõ `10+1` khi đang chọn nhiều dòng | khác có chủ ý |
| Gõ `+` vào ô fade: fade tới cue kế; `1/2`: lên 1 giây, xuống 2 giây | Có [cues] | Có; "cue kế" là cue kế cùng loại; nhận cả dấu phẩy thập phân | giống |
| Số cue của cue mới | Không nêu | Để trống | giả định |
| Sửa TIME bằng cách gõ | Không nêu | Có, trừ cue nối tiếp (giờ lấy theo cue nó đi sau); gõ như bảng hiện, có offset; cũng dời bằng kéo, S hoặc Option + mũi tên | giả định |
| Chiều cao dòng (cài đặt, khuyên Medium) | Có [cues] | Small, Medium, Large; mặc định Medium | giống |
| Sắp xếp | Không nêu | Luôn theo thời gian | giả định |

## Đồng hồ, cue kế, vùng dưới waveform

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Đếm tới cue kế và từ cue trước, là cài đặt | Có; vị trí, định dạng, mặc định không nêu [cues] | Cạnh đồng hồ: `1.1s` tới cue kế, `-2.1s` từ cue trước; mặc định bật | giả định |
| Nhãn cue kế và đếm ngược cỡ lớn ở vùng dưới waveform | Chín trang này không nêu; theo thiết kế mục 7, ở họ vùng này là video | Có | khác có chủ ý |
| Timeline Breakdown: mỗi loại cue một hàng, bật tắt bằng Cmd+T | Có [playback] [keys] | Có, ở vùng dưới waveform; mặc định tắt | giống |
| Kéo dưới waveform để đổi chiều cao | Có, chỉ đổi hiển thị [playback] | Có | giống |
| Go to Cue (Cmd+G): gõ số cue rồi Enter | Có [playback] | Có; không thấy thì báo | giống |

## Phím tắt của kế hoạch này

| Hành động | CuePoints [keys] | Cuebo | Trạng thái |
|---|---|---|---|
| Cue trước, cue kế | ↑ ↓ | ↑ ↓; kim phát tới cue đó và cue đó được chọn | giống |
| Bắt cue đang chọn vào kim phát | S | S; chọn nhiều thì cue sớm nhất tới kim phát, các cue khác giữ khoảng cách | giả định |
| Đặt nhãn cue đang chọn | L | L; thêm: khi không chọn đúng một cue thì lấy cue tại hoặc trước kim phát | giống |
| Đặt fade cue đang chọn | F | F, cùng quy tắc | giống |
| Giữ Option khi lùi/tiến để dời cả cue đang chọn | Có | Alt/Option + mũi tên, cùng ba cỡ bước; ngoài macOS bước lớn là Ctrl+Shift + mũi tên, vì Ctrl+Alt là AltGr trên nhiều bàn phím | khác có chủ ý |
| Bước lùi/tiến: nhỏ, vừa, lớn; đơn vị khung hoặc giây, đặt trong Settings > Shortcuts | Có; gợi ý 1 khung, 10 khung, 5 giây | Có; mặc định đúng gợi ý | giống |
| Gán lại phím nhóm phát và cue: bấm vào hành động rồi bấm phím; Delete để gỡ | Có | Có; Backspace và nút × cũng gỡ; Escape thôi chờ | giống |
| Hai phím di chuyển kéo theo biến thể Shift, Mod, Alt, Alt+Shift, Mod+Alt (Ctrl+Shift ngoài macOS) | Không nêu | Có; hai ô này chỉ nhận chữ cái và phím có tên (không nhận chữ số, dấu câu, Shift), và từ chối phím làm thành phím tắt cố định | giả định |
| Gán phím đang có ở ô khác | Không nêu | Lấy khỏi ô kia và báo; riêng biến thể của hai phím di chuyển thì từ chối | giả định |
| Nhóm Cmd cố định | Có | Có | giống |
| Tự gán phím số cho mười loại đang hiện đầu tiên (bật tắt được, khuyên để bật; tắt thì gán tay cho từng loại) | Có | Luôn theo vị trí: mười hành động "thả loại thứ N", gán lại phím được | khác có chủ ý |
| Cắt, sao chép, dán, chọn tất cả | Cmd+X, C, V, A | giống, Cmd thành Ctrl ngoài macOS | giống |
| Import từ file | Cmd+Shift+I | giống | giống |
| Export | Cmd+Shift+E | giống | giống |
| Go to Cue, Timeline Breakdown | Cmd+G, Cmd+T | giống | giống |
| Bật/tắt đặt nhãn khi tạo cue, tạm dừng khi đặt nhãn | Cmd+Option+L, Cmd+Option+P | giống trên macOS; ngoài macOS là Ctrl+Shift+L, Ctrl+Shift+P, vì Ctrl+Alt là AltGr trên nhiều bàn phím | khác có chủ ý |
| Audio Output | Cmd+Shift+, | Cmd/Ctrl+Shift+, mở Settings ở mục Audio Output; cố định, không gán lại được | giống |
| Chế độ căn media | Cmd+L | Có: Media Line-Up, Ctrl+L (Cmd+L trên Mac), gán lại được; mục Tools › Media Line-Up, và trong menu Tools trên macOS | giống |
| Import bằng OCR | Cmd+Shift+O | Không làm | khác có chủ ý |

## Cài đặt

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Không có nút Save; Restore Defaults chỉ đặt lại mục đang xem | Có [settings] | Có | giống |
| Cài đặt thuộc về ứng dụng trên máy đó; loại cue và tên track nằm trong file dự án | Có [settings] | Có | giống |
| Mục Cues: đặt nhãn khi tạo cue | Có; mặc định không nêu [cues] | Có; mặc định tắt | giả định |
| Mục Cues: khi đặt nhãn thì phát tiếp hay tạm dừng | Có; mặc định không nêu [cues] | Có; mặc định phát tiếp | giả định |
| Mục Cues: fade mặc định (giây) | Có; mặc định không nêu [cues] | Có; mặc định để trống | giả định |
| Mục Cues: đếm tới cue kế và từ cue trước | Có [cues] | Có; mặc định bật | giả định |
| Mục Cues: quay về điểm bắt đầu khi dừng | Có [cues] | Có (cùng công tắc với phím R) | giống |
| Mục Cues: tự cuộn bảng cue | Có [cues] | Có; mặc định bật | giả định |
| Mục Cues: kim phát đi theo khi dời cue | Có; bình thường là đi theo [cues] [keys] | Có; mặc định bật | giống |
| Mục Cues: chiều cao dòng, trình sửa cột | Có [cues] | Có | giống |
| Mục Tracks: cách hiện số track | Ba lựa chọn: số và tên, chỉ số, chỉ tên; mặc định không nêu [tracks] | Cùng ba lựa chọn; mặc định số và tên | giả định |
| Mục Tracks: về đầu khi đổi track | Có; tắt thì giữ nguyên vị trí thời gian; mặc định không nêu [tracks] | Có; mặc định bật | giả định |
| Mục Backup: tự sao lưu, chu kỳ, số bản giữ, thư mục, nút thử sao lưu | Có; tự sao lưu bật sẵn, các số mặc định không nêu; tắt tự sao lưu thì các ô khác mờ đi; nút thử báo có ghi được không [backup] | Có; 5 phút, 20 bản cho mỗi dự án; tắt tự sao lưu thì hai ô số mờ đi; nút Back Up Now | giả định |
| Mục Backup: gửi báo cáo lỗi ẩn danh | Có [backup] | Không có; Cuebo không gọi mạng | khác có chủ ý |
| Mục Shortcuts | Có [keys] | Có | giống |

## Track (phần kế hoạch 3 để lại)

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Nhân đôi track | Bấm phải [tracks] | Nút trong hộp thoại track; chép cả cue | khác có chủ ý |
| Edit All Tracks: đi lần lượt từng track | Có [tracks] | Có: lệnh **Edit All Tracks…** (menu dự án, và menu Track trên macOS) mở hộp thoại track ở track đầu, rồi nút track trước, track sau; không có phím. Mục ở menu dự án tắt khi chưa có track hay trong Show Mode; mục ở menu macOS lúc nào cũng bấm được, nhưng không làm gì khi chưa có track, khi Show Mode bật, hoặc khi đang mở một hộp thoại | giống |
| Tới cuối track | Nút; phím không nêu [playback] | Nút, và phím `.` (kế hoạch 14) | giả định |
| Thay file nhạc của track | Cue giữ nguyên timecode [tracks] | Cue giữ nguyên khung nên giữ nguyên timecode; cue nằm sau cuối file mới vẫn còn và chỉ dời lùi được | giống |

## Template

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Template là một bộ loại cue: tên, màu, thứ tự | Có [templates] | Có | giống |
| Lưu bằng File > Save Template…, đặt tên | Có [templates] | Save Template… trong menu dự án, và File › Save Template… trên macOS | giống |
| Nơi lưu | Thư mục Templates trong Documents của ứng dụng [templates] | `Documents/Cuebo/Templates`, file `.cuebo-template` | giống |
| Chọn template khi tạo dự án, ở màn hình khởi động | Có [templates] | Có | giống |
| Nạp template vào dự án đang mở thì cộng thêm, không thay thế | Có; loại đã có vẫn được thêm lần nữa, người dùng tự xóa bớt [templates] | Cộng thêm; loại trùng tên với loại đã có thì bỏ qua | khác có chủ ý |
| Xóa template | Không nêu | Xóa file trong thư mục | giả định |
| Template có sẵn | Không nêu | Không có | giả định |

## Nhập

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Nhập vào track đang chọn | Có [import] | Có | giống |
| File CSV và TAB | Có, hai lệnh riêng [import] | Một lệnh; tự nhận dấu phẩy, chấm phẩy hay tab: dấu có mặt trên nhiều dòng đầu nhất | khác có chủ ý |
| Bảng mã | Không nêu | UTF-8 có hoặc không có BOM; UTF-16 chỉ khi có BOM; file không phải UTF-8 được đọc như Latin-1 và hộp thoại cảnh báo chữ có dấu có thể sai | giả định |
| Bước ghép cột: timecode, tên cue, số cue, fade | Có [import] | Có, thêm ghi chú và loại cue | giống |
| Dòng tiêu đề | Không nêu | Tự đoán, có ô tích để sửa; dòng đầu có thời gian không bao giờ là tiêu đề | giả định |
| Dạng thời gian | Không nêu ngoài timecode | Timecode `HH:MM:SS:FF` hoặc giây thập phân tính từ đầu track | giả định |
| Timecode trong file đã gồm offset; chỉ cue nằm trong khoảng timecode của track mới vào | Có [import] | Có; báo số dòng bị bỏ và lý do | giống |
| Loại của cue nhập vào | Không nêu | Theo cột loại nếu có ghép (tên chưa có thì tạo loại mới), không thì theo loại người dùng chọn | giả định |
| Cue trùng | Không nêu | Dòng cùng loại, cùng khung với cue đã có hoặc với dòng trước trong file bị bỏ và được đếm | giả định |
| Cue vào loại khóa, ẩn hoặc ngoài solo | Không nêu | Bỏ và đếm; loại mặc định trong hộp thoại không chọn được loại ẩn, khóa hay ngoài solo | giả định |
| Ô số cue hoặc fade đọc không được | Không nêu | Trường đó để trống, cue vẫn vào | giả định |
| Cả lần nhập là một bước undo; cue vừa nhập được chọn | Không nêu | Có | giả định |
| Cue ở đúng 00:00:00:00 | Nhập đúng [import] | Nhập đúng | giống |
| Nhập XML của MA2, MA3, Hog 4 | Có [import] | Chưa có | về sau |
| Nhập bằng OCR từ video | Có [import] | Không làm | khác có chủ ý |

## Xuất

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Hộp thoại ba phần: loại cue, track (có Select All), tùy chọn theo định dạng | Có [export] | Có | giống |
| Một file cho mỗi track, hoặc một file chung | Có [export] | Có | giống |
| Chọn thư mục đích | Có [export] | Một file: hộp thoại lưu; mỗi track một file: chọn thư mục | giống |
| Thời gian đã cộng offset của track | Có [export] | Có | giống |
| CSV và TAB chung | Có; CSV có hai cột "note" và "info", mỗi cột chọn được là tên loại cue, timecode hoặc để trống; các cột khác, dòng tiêu đề, bảng mã không nêu [export] | Bố cục riêng (thiết kế mục 8): UTF-8, có dòng tiêu đề, cột Track, Time, Cue, Type, Label, Fade, Note; CSV có BOM để Excel đọc đúng tiếng Việt | khác có chủ ý |
| Loại và track được tích sẵn | Không nêu | Mọi track, và mọi loại hiện trên ít nhất một track được tích; loại ẩn trên tất cả các track đó hoặc ngoài solo có trong danh sách, chưa tích; loại khóa vẫn tích | giả định |
| Track không có cue nào để ghi | Không nêu | Không tạo file; nút Export tắt khi không còn gì để ghi | giả định |
| File đã có trong thư mục khi mỗi track một file | Không nêu | Nêu tên trong một câu hỏi, chỉ thay khi đồng ý | giả định |
| Xuất không đổi dự án | Không nêu | Không là bước undo, không đánh dấu dự án đã đổi | giả định |
| Tự đánh số cue lúc xuất, đặt màu cue theo loại | Có, ở định dạng bàn điều khiển có hỗ trợ [export] | Chưa có đặt màu; ở file MagicQ số cue nằm đầu tên vì MagicQ tự đánh số | về sau |
| Xuất sang bàn điều khiển và phần mềm khác | Có, nhiều định dạng [export] | Có hai định dạng: ChamSys MagicQ và marker Reaper (hai dòng dưới); các bàn khác chưa | về sau |
| Xuất cho ChamSys MagicQ: cùng hộp thoại, chọn loại cue và track, một file chung hoặc mỗi track một file | Có, ghi ra "MagicQ Cuelist CSV"; nhập trong MagicQ bằng Cue Stack, View TC, Import TC Timings [chamsys] | Có, "ChamSys MagicQ (CSV)"; nhập cùng đường đó | giống |
| Bố cục file ChamSys | Không nêu | Tiêu đề `Timecode,Name,Comment,Options`, rồi `hh:mm:ss.cc` (đã cộng offset), tên tối đa 15 byte, comment tối đa 159 byte, UTF-8 không BOM; đo bằng cách nhập vào MagicQ 1.9.8.3 (Demo Mode), chưa thử Frame Type khác EBU 25 | giả định |
| Xuất marker cho Reaper | Có, ở trang riêng của họ, chưa đọc [chamsys] | Có, "Reaper markers (CSV)": mỗi cue một marker, giờ tính từ đầu nhạc, không cộng offset hay pre-roll | giả định |
| Bố cục file Reaper | Không nêu | Cột `#`, `Name`, `Start`, `End`, `Length`, `Start` dạng `m:ss.mmm`; suy từ ảnh chụp cửa sổ Region/Marker Manager trong User Guide của Reaper, chưa thử trên Reaper thật | giả định |
| Xuất file âm thanh kèm LTC: chỉ LTC, LTC bên trái, LTC bên phải | Có [import] | Có, Export Audio File ở menu dự án, ba kiểu đó | giống |
| Định dạng file âm thanh xuất | Không nêu | WAV 24 bit, tần số của file nhạc, bắt đầu ở đầu pre-roll, mức LTC theo Settings; hủy hoặc lỗi thì không để lại file | giả định |

## Sao lưu

| Hành vi | CuePoints | Cuebo | Trạng thái |
|---|---|---|---|
| Tự sao lưu bật sẵn | Có [backup] | Có | giống |
| Tên bản sao lưu theo ngày giờ tạo | Có [backup] | `<tên dự án> YYYY-MM-DD HH.MM.SS.cuebo` | giống |
| Thư mục mặc định cạnh dữ liệu riêng của ứng dụng; chọn được thư mục khác | Có [backup] | Thư mục `Backups` trong thư mục dữ liệu của ứng dụng; chọn được thư mục khác | giống |
| Bản sao lưu là file dự án bình thường | Có [backup] | Có | giống |
| Khôi phục: mở bản sao lưu bằng Open, nên lưu ra tên mới trước | Có [backup] | Mở bằng Open; Cuebo mở nó như một dự án chưa lưu nên Save luôn hỏi tên mới; bản vừa mở coi như đã sao lưu cho tới khi sửa | khác có chủ ý |
| Chỉ sao lưu khi có thay đổi | Không nêu | Có: dự án có thay đổi chưa lưu và chưa có trong bản sao lưu gần nhất; dự án đã lưu mà không đổi thì không sao lưu | giả định |
| Sao lưu ngay | Không nêu | Nút Back Up Now trong Settings > Backup, chạy cả khi tự sao lưu tắt | giả định |
| Sao lưu không đổi dự án | Không nêu | Không lưu, không đánh dấu đã lưu, không thêm bước undo | giả định |
| Sao lưu hỏng | Không nêu | Báo một lần, báo lại sau khi có một lần thành công | giả định |
| Số bản giữ tính theo đâu | Không nêu | Theo từng tên dự án | giả định |
