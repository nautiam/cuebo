# Thuật ngữ tiếng Việt của Cuebo

Bảng này giữ một cách viết cho mỗi thuật ngữ trong giao diện (`app/src/i18n/vi.json`), hướng
dẫn sử dụng và `README.vi.md`. Cách viết được chọn là cách giao diện dùng nhiều nhất. Viết
thêm chữ mới thì theo bảng này; cột **Không viết** được test `app/src/i18n/viTerms.test.ts`
kiểm, nên chữ trong cột đó làm test hỏng.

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
| delete | xoá | xóa |
| lock / unlock | khóa / mở khóa | khoá |
| cancel | hủy | huỷ |
| depending on | tùy | tuỳ |
| click / double-click | bấm / bấm đúp | nhấp, nhấp đúp |
| press (một phím) | nhấn | |
| type (gõ chữ) | gõ | |
| import / export | nhập / xuất | |
| chase (timecode vào) | chạy theo | |

Chữ có dấu theo kiểu cũ (*khóa*, *hủy*, *tùy*) và kiểu mới (*xoá*) đang đứng cạnh nhau, vì
mỗi chữ theo cách giao diện dùng nhiều nhất. Muốn thống nhất một kiểu thì đổi cả bảng này,
`vi.json` và hướng dẫn trong cùng một thay đổi.
