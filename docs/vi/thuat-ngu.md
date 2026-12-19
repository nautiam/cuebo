# Thuật ngữ tiếng Việt của Cuebo

Bảng này giữ một cách viết cho mỗi thuật ngữ trong giao diện (`app/src/i18n/vi.json`), hướng
dẫn sử dụng và `README.vi.md`. Cách viết được chọn là cách giao diện dùng nhiều nhất. Viết
thêm chữ mới thì theo bảng này; cột **Không viết** được test `app/src/i18n/viTerms.test.ts`
kiểm, nên chữ trong cột đó làm test hỏng.

Dấu thanh theo kiểu cũ (xóa, hủy), chủ dự án chọn ngày 18/12. Với vần mở oa, oe, uy (không có
phụ âm cuối), dấu đặt ở nguyên âm đầu: xóa, khóa, hòa, khỏe, hủy, tùy, thủy. Vần có phụ âm cuối
(hoàng, toán, khuyết, chuyển) và vần sau qu (quý, quả) thì hai kiểu như nhau. Test kiểm luật này
theo vần, không theo danh sách chữ.

Thuật ngữ nghề nghiệp giữ tiếng Anh, như giao diện: Track, Cue, Offset, Pre-roll, Frame
rate, Timecode, LTC, MTC, Art-Net, OSC, Show Mode, Solo, Undo, Redo, template.

| English | Tiếng Việt | Không viết |
|---|---|---|
| track | track. *Bản nhạc* chỉ dùng khi giải thích track là gì. | |
| cue type | loại cue | |
| next track (track phát sau) | track kế | |
| next cue (cue sắp tới) | cue kế | |
| Previous / Next (một cặp) | trước / sau: **Track trước**, **Track sau** | |
| slot (Slot 1, 2, 3 của thiết bị) | khe: **Khe 1** | |
| Media 2, Media 3 | Media 2, Media 3 | |
| Settings | Cài đặt | |
| audio input | đầu vào âm thanh | ngõ vào |
| audio output | đầu ra âm thanh | ngõ ra |
| input device / output device | thiết bị vào / thiết bị ra | |
| channel | kênh | |
| frame (đơn vị) | khung | |
| sample (âm thanh) | mẫu | |
| sample rate | tần số lấy mẫu (giao diện chưa dùng chữ này; đây là chữ chuẩn) | tần số mẫu |
| playhead | kim phát | |
| waveform | dạng sóng | |
| network interface | giao diện mạng | |
| audio interface, MIDI interface (thiết bị) | interface | |
| destination (OSC) | đích | |
| label / note | nhãn / ghi chú | |
| backup (một bản) | bản sao lưu | |
| folder | thư mục | |
| dialog | hộp thoại | |
| play / pause / stop | Phát / Tạm dừng / Dừng | |
| delete | xóa | xoá |
| lock / unlock | khóa / mở khóa | khoá |
| cancel | hủy | huỷ |
| depending on | tùy | tuỳ |
| click / double-click | bấm / bấm đúp | nhấp, nhấp đúp |
| press (một phím) | nhấn | |
| type (gõ chữ) | gõ | |
| import / export | nhập / xuất | |
| chase (timecode vào) | chạy theo | |
| seek / move the playhead | dời kim phát | |
| bottom bar | thanh dưới cùng | |
| A–B loop | vòng lặp A–B | |
| ruler | thước | |
| freewheel | chạy đà | |
| level meter | đồng hồ mức | |
| routing | định tuyến | |
| shared delay (D) | độ trễ chung | |
| overview strip | dải tổng quan | |
