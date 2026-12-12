# Son Vu Media: lọc ảnh sự kiện tự động

Ứng dụng cài trên máy (Windows 10/11 và macOS) cho dân media: thả thư mục ảnh RAW/JPEG của một sự kiện
vào, ứng dụng tự chấm điểm từng ảnh trên thang 10, loại ảnh hỏng và xuất ra thư mục đã lọc. Chạy hoàn
toàn bằng CPU, không cần card đồ hoạ, không gửi ảnh đi đâu.

## Dùng thế nào

1. Mở Son Vu Media, kéo thư mục ảnh vào (hoặc bấm để chọn). Mỗi thư mục là một **phiên** có tab riêng;
   bấm **+ Phiên mới** hoặc kéo nhiều thư mục vào cùng lúc để lọc nhiều sự kiện. Các phiên được phân tích
   lần lượt để máy cũ không bị đuối, và tự mở lại khi bật ứng dụng (giữ cả các ảnh bạn sửa tay).
   Có thẻ nhớ thì bấm **Chép từ thẻ nhớ…** để chép an toàn trước (kiểm tra checksum, có thể sao lưu thêm một ổ).
2. Ứng dụng chấm điểm và chia ảnh thành **Đã chọn**, **Cần xem lại**, **Bị loại** kèm lý do.
3. Bấm vào ảnh để xem điểm từng tiêu chí, khung khuôn mặt, mắt nhắm. Cuộn chuột hoặc chụm hai ngón để phóng
   to, kéo để di chuyển, nhấp đúp (hoặc phím `Z`) để xem 100% kiểm tra độ nét, phím `F` về vừa khung.
   Phím `P` chọn, `X` loại, `U` trả về quyết định của AI, `←` `→` chuyển ảnh; bật «Tự sang ảnh kế» thì
   chấm xong tự mở ảnh tiếp theo (bàn tay trái làm hết). Phím `1`–`5` gắn sao, `0` bỏ sao, `6`–`9` nhãn màu
   Đỏ / Vàng / Xanh lá / Xanh dương. Khung «Soi mặt 1:1» ở góc (phím `L`) hiện khuôn mặt chính, hoặc vùng nét
   nhất khi không có người, ở đúng 100% điểm ảnh. Phím `G` so sánh với các tấm cùng loạt liên thanh; ở lưới
   tích 2–4 ảnh rồi bấm `C` để so sánh cạnh nhau, phóng to và kéo cùng lúc.
   Chọn **Thể loại chụp**: Cưới / Sự kiện, Studio chân dung (giữ nhiều dáng, nhắm mắt chỉ cảnh báo, khắt khe
   nét ở mắt), Sản phẩm (bỏ qua mặt, gom theo góc, loại ảnh rung nhẹ).
   Chọn nhiều ảnh một lúc ngay ở lưới: bấm ô tròn ở góc ảnh (hoặc Ctrl+bấm), Shift+bấm để tích cả dải,
   **Ctrl+A** hoặc ô «Tích tất cả» để tích mọi ảnh đang hiện, rồi bấm Chọn / Xem lại / Loại / Theo AI
   (hoặc phím `P` `X` `U`) cho cả nhóm; `Esc` bỏ tích.
4. Bấm **Trò chuyện với AI** để yêu cầu bằng lời: «ưu tiên ảnh có người cười», «chỉ giữ 300 ảnh»,
   «tôi thích ảnh tông tối», «chọn theo phong cách của tôi»… AI chỉnh cách chấm và chọn lại ngay.
   Gợi ý bấm nhanh chia 6 nhóm: loại sự kiện (đám cưới, hội nghị, sân khấu, tiệc, ảnh nhóm, thể thao),
   người & khuôn mặt (mắt mở, khẩu hình/há miệng, mặt nghiêng, nhân vật chính), bố cục & kỹ thuật,
   số lượng, gu của tôi, hỏi & hoàn tác («tóm tắt phiên này», «vì sao nhiều ảnh bị loại»,
   «AI đã học được gì từ tôi», «hoàn tác», «đặt lại mặc định»).
   AI trong máy hiểu các yêu cầu thường gặp, chạy offline. Máy nào đã cài **Claude Code** và đăng nhập tài
   khoản Claude thì bật «Dùng Claude» để hỏi tự do (dùng tài khoản của bạn, không cần API key).
5. Bấm **Xuất ảnh chọn** (một chạm):
   - Ảnh đã chọn được chép vào thư mục con mang tên thư mục gốc thêm `_anh chon`, ngay trong thư mục gốc,
     để lưu trữ cùng show. Ví dụ `261104_van nghe cong doan/261104_van nghe cong doan_anh chon/`.
     Ảnh gốc giữ nguyên; bản chép giống hệt từng byte, có kiểm tra checksum. Xuất lại thì bỏ qua file đã có.
   - Sau đó cả thư mục được chép tiếp vào thư mục **Google Drive** bạn chọn (app Google Drive for desktop
     trên máy tự tải lên). Lần đầu app hỏi thư mục Drive, từ đó nhớ luôn, đổi ở mục «Khi xuất».
     Mẹo: đặt thư mục Drive đó ở chế độ «Bất kỳ ai có đường liên kết đều xem được» một lần, mọi show
     bên trong tự có quyền xem. Trên Mac app tự chép link thư mục; trên Windows chuột phải thư mục →
     Google Drive → «Sao chép đường liên kết».
   - **Xuất ra thư mục khác…** vẫn có khi cần chép (hoặc chuyển) sang một chỗ khác.

   Công tắc **AI tự chọn** trên thanh công cụ: tắt thì AI vẫn chấm điểm, ghi chú và gợi ý từng ảnh nhưng
   không chọn sẵn ảnh nào (tab «Chưa chọn»), bạn tự chọn bằng P / X. Bật lại thì AI chọn như cũ; ảnh bạn
   đã chọn tay giữ nguyên ở cả hai chế độ.

```
Ten-su-kien_anh chon/
  (ảnh đã chọn nằm ngay ở đây, giữ nguyên tên và định dạng; ảnh ở thư mục con của show cũng chép thẳng vào đây, trùng tên thì thêm _2)
  Can-xem-lai/          (chỉ khi bật «Gồm cả ảnh Cần xem lại»)
  Bi-loai/              (chỉ khi bật «Gồm cả ảnh bị loại»)
    Nham-mat/  Mo-net/  Chay-sang/  Thieu-sang/  Nghieng/ ...
  bao-cao.csv, tong-ket.txt   (chỉ khi bật «Kèm file báo cáo»)
```

Mặc định chỉ xuất ảnh đã chọn, không kèm ảnh bị loại hay file báo cáo.

**Chất lượng ảnh giữ nguyên tuyệt đối**: file RAW, JPEG cùng tên và `.xmp` được chép hoặc chuyển nguyên
bản từng byte, không nén lại, không chuyển định dạng. Ảnh hiện trong ứng dụng chỉ là bản xem nhanh.

## Ứng dụng chấm những gì

| Tiêu chí | Đo bằng |
|---|---|
| Phơi sáng | Histogram: cháy sáng, đen kịt, quá sáng/tối, tương phản |
| Độ nét | Laplacian theo ô, lấy vùng nét nhất (chủ thể), trừ nhiễu |
| Bố cục | Bản đồ chủ thể, quy tắc 1/3, chủ thể sát mép, đường chân trời nghiêng |
| Màu sắc | Độ rực màu, ám màu |
| Nhiễu | Ước lượng nhiễu theo ISO |
| Người | YuNet tìm khuôn mặt, đo mắt nhắm, mặt mờ, mặt tối, quay nghiêng, bị cắt khung |

Điểm cuối là trung bình có trọng số (chọn kiểu Sự kiện, Cân bằng, Chân dung, Phong cảnh hoặc tự kéo),
có trần cho lỗi nặng: ảnh mờ tối đa 4,5; phơi sáng hỏng tối đa 5; người nhắm mắt tối đa 5,5.

## Vì sao chạy nhanh trên máy cũ

- Không giải mã RAW: đọc ảnh JPEG xem trước mà máy ảnh đã nhúng sẵn trong file RAW (chỉ đọc đúng
  đoạn byte đó), giải mã ở 1/2 đến 1/8 kích thước ngay trong bộ giải mã JPEG.
- Hai lượt: ảnh hỏng nặng (mờ, phơi sáng hỏng) bị loại ngay, không chạy AI khuôn mặt.
- AI khuôn mặt YuNet chỉ 230 KB, chạy bằng tract (Rust thuần), không cần GPU hay thư viện ngoài.
- Dùng mọi nhân CPU trừ một nhân để giao diện vẫn mượt. Mở lại thư mục cũ thì lấy kết quả đã lưu.

Chạy thử trên máy dev: khoảng 60 ms/ảnh mỗi luồng với ảnh JPEG 1024 px (chưa tính AI khuôn mặt).
Cần đo lại trên máy Windows cũ của Sơn với thư mục RAW thật.

## AI học theo cách bạn chọn

Mỗi lần bạn bấm **Chọn (P)** hoặc **Loại (X)** trên một ảnh, AI học ngay lựa chọn đó vào hồ sơ của
**loại sự kiện** đang chọn (Cưới, Hội nghị, Sân khấu…) và chấm lại cả thư mục. Đủ 20 lựa chọn (ít nhất
5 giữ, 5 bỏ) là AI bắt đầu chấm theo gu của bạn. Lựa chọn bằng tay được tính nặng gấp 3 ảnh để AI tự
quyết; càng nhiều lựa chọn và AI càng tái hiện đúng thì gu của bạn càng chiếm nhiều phần điểm (từ 50% khi đủ 20 lựa chọn, tới 95%),
và có thể giữ lại cả những ảnh mà luật cứng định loại (trừ mắt nhắm của nhân vật chính, ảnh hỏng,
ảnh trùng). Mỗi lần xuất, AI cũng học từ toàn bộ thư mục.

**AI nhìn ảnh**: ngoài các con số đo được, mỗi ảnh có một «dấu vân hình» do mô hình MobileNetV2 (chạy
trên CPU, không cần mạng) tạo ra. AI so ảnh mới với những ảnh bạn từng giữ và từng bỏ ở các show khác,
nên học được cả kiểu khoảnh khắc, khung hình, dáng người bạn thích. Dấu vân hình gồm ba phần: trong
ảnh có gì, cái gì nằm ở góc nào của khung (bốn phần tư khung hình), và chỗ mắt người xem bị hút vào
(chủ thể đặt ở đâu, to hay nhỏ). Nhờ đó AI nhớ được bố cục và góc máy bạn hay chọn, không cần Claude.

**Mắt mở hay nhắm**: một mô hình nhỏ chuyên nhận mắt (open-closed-eye-0001 của OpenVINO, 46 KB, chạy
trên CPU) xem từng mắt, kết hợp với phép đo độ cao tròng đen. Nếu AI nhìn sai, mở ảnh và bấm «Mở» hoặc
«Nhắm» cạnh từng người: ảnh đó sửa ngay, và AI chỉnh lại cách xét mắt cho mọi ảnh khác theo những lần
bạn sửa. Khi bạn chọn một ảnh mà AI tưởng là nhắm mắt, AI cũng coi đó là gợi ý nhẹ rằng mắt đang mở.
Các lần sửa mắt cũng được chia sẻ qua thư mục học chung giữa các máy.

**Khẩu hình, góc mặt, hướng nhìn**: cạnh từng người còn có nút bật tắt giống nút mắt: Khẩu hình
(Đẹp / Xấu), Góc mặt (Thẳng / Nghiêng), Hướng nhìn (Ngẩng / Cúi). AI tự đoán sẵn từ các điểm mốc khuôn
mặt (miệng há bao nhiêu, mặt quay bao nhiêu, mũi nằm thấp hay cao so với mắt và miệng). Bấm sửa khi AI
đoán sai: ảnh đó đổi ngay, và AI học lại ngưỡng của bạn cho mọi ảnh khác (ghi «bạn sửa», bấm ↺ để trả
về AI). Người phát biểu một mình trong khung mà cúi đầu (đọc giấy) thì vào «Cần xem lại»; nói với AI
«người phát biểu cúi đầu vẫn giữ» để tắt.

**Ảnh gắn sao trên máy ảnh**: app đọc số sao bạn gắn ngay trên máy (Canon, Nikon, Sony, Fujifilm,
cả sao gắn sau trong Lightroom/Bridge qua file .xmp) và ảnh khóa bảo vệ. Khi thư mục có ảnh gắn sao,
thanh công cụ hiện ô ★: «Chỉ lọc ảnh có sao» (bỏ ảnh không sao, AI lọc tiếp trong số ảnh có sao: mắt
nhắm, mờ, trùng…) hoặc «Lấy luôn ảnh có sao» (chọn đúng những ảnh bạn gắn sao).

Tab **★ Gắn sao** gom riêng ảnh có sao, lọc nhanh theo 1★ đến 5★ (ví dụ «3★ trở lên»). Trong tab có:
- **Dạy AI theo ảnh gắn sao**: ảnh có sao (theo mức đang lọc) là ảnh bạn giữ, còn lại là ảnh bỏ, AI học
  cả thư mục như khi bạn chọn tay.
- **Xuất ảnh gắn sao**: chép đúng những ảnh đó (kèm RAW/JPEG/.xmp cùng tên) vào thư mục `_anh chon`.

**★ Chép nhanh ảnh gắn sao…** (thanh công cụ, cần gấp khi chưa kịp lọc trên máy): chọn thẳng thẻ nhớ
(hoặc thư mục bất kỳ) và nơi lưu, chọn mức sao. App chỉ đọc số sao, không phân tích ảnh, rồi chép những
ảnh đó vào `<nơi lưu>/<tên thư mục nguồn>_anh sao/`, có kiểm tra checksum, ảnh trên thẻ giữ nguyên.
Tích «Chép xong thì cho AI lọc tiếp các ảnh này» nếu muốn AI chấm tiếp.

**Ảnh chụp liên tiếp**: các tấm trong một loạt được gom theo hình (cùng cảnh, cùng người, xê dịch hay zoom
nhẹ vẫn là một loạt), mỗi loạt chỉ giữ tấm đẹp nhất (hoặc số tấm bạn đặt ở «Mỗi loạt giữ»). App so cả vị
trí và số người trong khung: 6 nhóm lần lượt lên nhận giải trên cùng sân khấu là 6 cảnh khác nhau, không
gộp làm một. App còn **nhận ra từng người** (mô hình SFace, chạy trên CPU, cho tối đa 6 khuôn mặt lớn
nhất mỗi ảnh): sinh viên lần lượt lên nhận bằng từ cùng một lãnh đạo, đứng đúng một chỗ, chụp cách nhau
vài giây, vẫn là mỗi người một cảnh, mỗi cảnh giữ tấm đẹp nhất. Ngược lại, cùng một nhóm người chụp
kéo dài vài giây (mọi người xê dịch, đổi dáng) vẫn được gộp là một cảnh, nên không chọn thừa. App
không dựa vào khoảng cách thời gian để tách nhóm: chỉ dựa vào hình, số người và mặt người. Ảnh đông người ưu tiên tấm có nhiều
người mở mắt và ngẩng đầu nhất.
Cảnh nào bạn bấm từ 3 tấm trở lên (cảnh có từ 2 người: từ 2 tấm) mà AI chưa chọn tấm nào, AI giữ tấm
đẹp nhất nếu dùng được (không
nhắm mắt, không mờ mặt), để mỗi nhóm có một ảnh. Nói với AI «mỗi nhóm nhận giải giữ 1 ảnh» để bật lại
nếu đã tắt.

**Cột bên phải (bộ lọc nhanh)**: số ảnh từng mục (Đã chọn, Cần xem lại, Bị loại, Gắn sao), **mức ảnh**
theo điểm AI (Ưu tiên chọn 9–10, Ảnh tốt 8–8,9, Dùng được 6,5–7,9, Cân nhắc loại dưới 6,5; điểm 10 tương
ứng thang 100), **loại ảnh**, **nhân vật quan trọng**, lý do loại, và thanh kéo cỡ ảnh thu nhỏ. Bấm một dòng
để lọc, bấm lại để bỏ; các bộ lọc cộng dồn với tab đang mở.

**Loại ảnh và đủ câu chuyện**: AI gợi ý mỗi ảnh thuộc loại nào: Toàn cảnh (quy mô sự kiện), Phát biểu
(người một mình ở micro, sân khấu), Nhân vật (gương mặt, cảm xúc), Tương tác (bắt tay, trao đổi, trao quà),
Tập thể (nhóm cùng nhìn máy), Hoạt động, Chi tiết (bục, biểu trưng, tài liệu) và Khoảnh khắc (cười, cổ vũ).
Một sự kiện không chỉ giữ toàn ảnh đẹp: loại ảnh nào có trong show mà chưa có tấm nào được chọn thì AI giữ
tấm đẹp nhất của loại đó nếu dùng được (tắt ở «Đủ loại ảnh kể câu chuyện»). Khi xuất có thể tích «Chia ảnh
chọn vào thư mục theo loại ảnh» (Toan-canh, Phat-bieu, Chi-tiet…), vẫn là bản chép, ảnh gốc giữ nguyên.

**Nhân vật quan trọng**: mở ảnh, bấm **♛ Nhân vật quan trọng** cạnh khuôn mặt (đặt tên nếu muốn, ví dụ
«Thầy Hiệu trưởng»). App nhận ra người đó trong mọi ảnh, mọi show sau, bằng khuôn mặt; ảnh có họ không bị loại
vì lỗi nhẹ (điểm thấp, bố cục, nhiễu, hơi nghiêng, lệch sáng: vào «Cần xem lại»), và mỗi khoảnh khắc giữ ảnh
đẹp nhất của họ. App không tự đoán ai là ai: chỉ nhận ra người bạn đã đánh dấu. Chuột phải vào khuôn mặt ở
cột bên phải để đổi tên hoặc bỏ đánh dấu.

Ảnh có độ phân giải thấp (cạnh dài dưới 2000 px) được ghi chú «đủ đăng web, chưa đủ in lớn».

**Crop ảnh** (phím C trong trình xem ảnh): kéo khung giữ lại, chọn tỉ lệ (tự do, như gốc, 1:1, 3:2, 4:3,
4:5, 16:9, 9:16…), Enter lưu. Giữ **Shift** khi kéo thì khung giữ nguyên tỉ lệ, chỉ to nhỏ; cuộn chuột
cũng phóng to thu nhỏ khung. Lưu xong app hiện ảnh thành quả (bấm «Sửa crop» để chỉnh tiếp).
**Ctrl+Z** hoàn tác, **Ctrl+Y** (hoặc Ctrl+Shift+Z, trên Mac dùng ⌘) làm lại, cả khi đang kéo khung lẫn
với crop đã lưu. Ảnh gốc không bao giờ bị sửa; chỉ bản xuất được cắt:
- JPEG: cắt thẳng trên dữ liệu nén, phần giữ lại giống từng điểm ảnh của file gốc, không nén lại, giữ EXIF
  và màu. Mép trái/trên có thể rộng hơn khung vài điểm ảnh (khối 8–16 px của JPEG), không bao giờ hẹp hơn.
- RAW: file RAW chép nguyên vẹn, kèm khung crop trong file `.xmp` (Lightroom, Camera Raw, Bridge mở ra
  là đã crop, vẫn chỉnh lại được) và một JPEG đã cắt từ ảnh JPEG cỡ lớn máy ảnh nhúng trong RAW. Chọn
  kiểu ở mục «Khi xuất». Có file JPEG đi kèm RAW thì JPEG đó được cắt, không tạo thêm.

**Học từ show cũ…**: chọn thư mục một show đã lọc xong, xếp kiểu gì cũng được. App tự nhận ra thư mục
ảnh bạn đã chọn bằng hình (cùng giờ chụp và trông giống nhau, kể cả đã đổi tên, chỉnh màu, xuất lại),
coi ảnh gốc có bản trong đó là ảnh bạn giữ, còn lại là ảnh bỏ, rồi học luôn cả show. Chỉ có ảnh đã chọn
thì app coi tất cả là ảnh bạn thích.

**AI học tấm nào bạn chọn trong một loạt**: khi học show cũ (hay khi bạn tự Chọn/Loại trong phiên), app chia
ảnh thành từng loạt cùng cảnh (chụp liên tiếp, cùng nhóm người) và so tấm bạn giữ với tấm bạn bỏ trong cùng
loạt: ngẩng hay cúi đầu (của từng người trong nhóm), nhìn máy hay quay đi, mắt, khẩu hình, độ nét… Khi lọc
show mới, tấm đẹp nhất của mỗi loạt được chọn theo cách bạn chọn, kể cả khi số đo kỹ thuật của tấm khác cao
hơn. Lựa chọn của chính bạn (tự bấm, hay từ show cũ) không bao giờ bị lựa chọn của AI ghi đè khi mở lại show đó.

**Ảnh toàn cảnh, người phát biểu ở xa**: khi mọi khuôn mặt trong ảnh đều nhỏ (chụp từ cuối hội trường), app
tìm thêm mặt ở xa trên 9 vùng của ảnh rồi xem lại từng mặt ở độ phân giải gốc, nên vẫn đo được mắt, đầu và nhận
ra người đó. Đánh dấu người phát biểu là ♛ nhân vật quan trọng một lần: ở mọi ảnh toàn cảnh, người đó luôn được
coi là nhân vật chính và được xét mắt/đầu, dù đứng xa và nhỏ hơn khán giả hàng đầu. Ảnh toàn cảnh có người
phân tích lâu hơn khoảng 1 giây mỗi ảnh.

**Học từ 2 phiên đang mở…**: mở một phiên thư mục ảnh gốc của show và một phiên thư mục ảnh bạn đã chọn
từ show đó (để ở đâu cũng được), chờ phân tích xong rồi bấm nút này, chọn phiên nào là ảnh gốc, phiên nào
là ảnh đã chọn. App so từng ảnh bằng giờ chụp và hình, học ảnh gốc nào bạn giữ, ảnh nào bạn bỏ, chấm lại
các phiên cùng loại sự kiện và báo AI giờ chọn trúng bao nhiêu ảnh bạn đã chọn.

**Làm trên nhiều máy (Win và Mac)**: ở mục «AI học theo bạn», chọn cùng một thư mục trên Google Drive ở
mỗi máy. Mỗi máy ghi lựa chọn của mình vào file riêng trong đó (không bao giờ ghi đè nhau); khi mở hay
chấm ảnh, app gộp lựa chọn của mọi máy rồi học lại. Cài lại hay cập nhật app không mất gì: dữ liệu học
nằm ở `%LOCALAPPDATA%\vn.sonvumedia.rawpick` (Windows) hoặc `~/Library/Application Support/vn.sonvumedia.rawpick` (Mac).

AI học từ: phơi sáng, độ nét, bố cục, vị trí và cỡ nhân vật chính, chủ thể sát mép, màu, nhiễu, mắt,
**khẩu hình miệng** (đang nói, há miệng), **góc mặt nghiêng**, số người, độ sáng tổng. Mặt nghiêng không
bị trừ điểm sẵn: AI theo gu của bạn. Ảnh đông người chỉ xét mắt của 2 người chính; mặt người đủ sáng thì
vùng cháy sáng ở nền (màn chiếu, đèn) chỉ bị trừ nhẹ. Mọi thứ nằm trên máy, không gửi đi đâu.

**Nét mặt.** Với khuôn mặt đủ lớn, AI đọc nét mặt (cười, bình thường, ngạc nhiên, khó chịu, buồn…) bằng
mô hình MobileFaceNet FER. Khung «Khuôn mặt» trong ảnh to hiện dòng «Nét mặt». AI học gu dùng thêm ba
con số: mọi người cười nhiều hay ít, người có nét mặt khó chịu nhất, nhân vật chính có cười không. Bạn
hay giữ ảnh mọi người cười thì AI tự nghiêng về những ảnh đó.

**Số ảnh mỗi chủ thể.** Như cách bạn giao ảnh: mỗi lượt phát biểu giữ 3–5 tấm đẹp nhất, mỗi nhóm chụp
tập thể khoảng 3 tấm, mỗi nhân vật quan trọng chụp riêng khoảng 3 tấm. Ảnh tốt vượt quá số đó vào mục
«Bị loại: Đã đủ ảnh chủ thể này» (vẫn xem và chọn lại được). Khi chủ thể mới có 1–2 tấm được chọn, AI
lấy thêm tấm đẹp kế tiếp (gần đủ điểm, không nhắm mắt, không cúi đầu, không nhăn mặt) cho đủ 3. AI nhận
ra cùng một người, cùng một nhóm nhờ dấu vân khuôn mặt; cùng người nhưng cách nhau hơn 10 phút là lượt
khác. Tắt được trong Tuỳ chọn.

**AI tự rèn.** Sau mỗi lần học («Học từ show cũ…», «Học từ 2 phiên đang mở…») hoặc khi bấm «AI tự
rèn lại», AI tự làm bài kiểm tra trên mọi show bạn đã dạy:
1. Che lựa chọn của bạn, học gu từ các show *khác* (như thể show này là show mới, không nhìn trước đáp án).
2. Tự chọn lại cả show, so với ảnh bạn thật sự giữ (điểm khớp F1: vừa chọn trúng ảnh bạn giữ, vừa không
   chọn thừa).
3. Thử lần lượt từng cài đặt (điểm để chọn, mức dựa vào gu đã học, cách chọn trong một loạt ảnh, số ảnh
   mỗi người phát biểu / nhóm / nhân vật, giữ cảnh chụp nhiều tấm, đủ loại ảnh), giữ bộ khớp bạn nhất.
   Chỉ đổi khi khớp hơn rõ rệt.
4. Đúc kết cách bạn chọn: giữ bao nhiêu % ảnh, mấy tấm mỗi người phát biểu, mỗi nhóm, mỗi loạt ảnh, hay giữ
   loại ảnh nào, ảnh cười hay không.

Kết quả hiện trong khung «AI học theo bạn» và áp dụng ngay cho các phiên cùng loại sự kiện (tắt được bằng
tuỳ chọn «AI tự kiểm tra… và tự chỉnh»). Bài kiểm tra lấy từ phần phân tích app đã lưu của các show đó,
không cần mở lại thư mục.

**Học từ ảnh đã đăng.** Ảnh khách đã đăng (website, Facebook) là ảnh đẹp đạt chuẩn. Bấm «Học từ ảnh đã
đăng…»: dán link trang web (ví dụ https://www.hanu.vn), chọn số năm gần đây, app tự đi qua các bài viết,
bỏ bài cũ hơn mốc, bỏ logo, banner, hình nhỏ, hình lặp trên mọi trang, tải ảnh bài viết về máy (thư mục
dữ liệu của app, `anh-da-dang`). Facebook bắt đăng nhập nên app không tự lấy: tải album về một thư mục rồi
bấm «Chọn thư mục ảnh đã đăng». AI dùng các ảnh này để:
- học phong cách: ảnh nhìn giống kiểu được đăng thì được cộng điểm (chỉ dùng để so hình, không tính là
  lựa chọn giữ/bỏ của bạn, không làm lệch bài tự kiểm tra);
- học nhân vật: ai xuất hiện trong nhiều ảnh đã đăng (lãnh đạo, khách mời) thành nhân vật quan trọng, đổi
  tên được trong ảnh to.

**Định dạng ảnh.** App đọc ảnh RAW của mọi hãng, JPG, TIFF, PNG, WebP, BMP, GIF, TGA và ảnh điện thoại
HEIC/HEIF (iPhone; HIF của Fujifilm, Canon), không cần cài thêm gì. Trong «Khi xuất» chọn «Định dạng ảnh
khi xuất»: giữ nguyên như máy chụp, JPG (kèm chất lượng), PNG, TIFF hoặc WebP. Nút «Chuyển định dạng thư
mục…» chuyển cả một thư mục bất kỳ (ví dụ ảnh điện thoại sinh viên gửi) sang JPG, lưu vào «<thư mục>_JPG»
bên cạnh. Ảnh gốc luôn giữ nguyên; ảnh đã đúng định dạng thì chép nguyên, không nén lại.

## Đăng ảnh ngay tại sự kiện

Cho sự kiện cần đăng fanpage liên tục:

1. Bấm **● Theo dõi thư mục trực tiếp…** và chọn thư mục sẽ chép ảnh vào (thẻ nhớ, ảnh máy ảnh truyền Wi-Fi). Thư mục trống cũng được.
2. Ảnh mới vào là app tự lọc sau vài giây, lưới ảnh vẫn hiện để chọn tay thêm.
3. **Đăng nhanh** gửi ảnh đã chọn chưa gửi lần nào thành JPG gọn (2048px, đúng chiều, theo khung crop, tên theo giờ chụp) vào thư mục `<tên show> - dang ngay` trên Google Drive. Bật **Tự gửi** để app tự gửi mỗi lần lọc xong.
4. Mở Google Drive trên điện thoại, chọn ảnh và đăng.

Ảnh gốc không bị đổi. Mỗi ảnh chỉ gửi một lần.

## Các tuỳ chọn

AI trong ứng dụng gợi ý nên bật gì cho từng thư mục, bạn quyết định. Nếu bật «Để AI tự bật», AI chỉ được
tự bật những việc chạy trên máy; việc chia sẻ, đăng bài luôn chờ bạn.

| Tuỳ chọn | Trạng thái |
|---|---|
| Đủ khoảnh khắc: mỗi khoảnh khắc giữ ít nhất 1 ảnh | Có |
| Sửa thay vì loại: ảnh hơi nghiêng, lệch sáng nhẹ vào «Cần xem lại» kèm gợi ý sửa | Có |
| Gộp nhiều máy: chung dòng thời gian, chỉnh lệch giờ từng máy | Có |
| Chép thẻ an toàn | Có |
| Báo cáo buổi chụp | Có (cảnh báo bụi cảm biến: sau) |
| Nhân vật chính (cô dâu, chú rể, diễn giả) | Giai đoạn 2 |
| Giao ảnh ngay lên Google Drive | Giai đoạn 2 |
| Logo / watermark | Giai đoạn 2 |
| Kiểm tra trước khi đăng fanpage | Giai đoạn 3 |
| Khách tìm ảnh bằng selfie | Giai đoạn 4 |

## Bản web (dùng song song, kể cả từ xa)

Ứng dụng trên máy tính tự mở thêm một bản web giống hệt giao diện trong app. Ảnh vẫn nằm và được xử lý
trên máy tính đó; trình duyệt chỉ nhận ảnh thu nhỏ và ảnh xem trước. Bản web có đủ quyền như app: duyệt
thư mục trên máy, lọc, gom, chuyển, xuất ảnh, chat với AI. Máy phải bật và đang mở Son Vu Media.

Cài đặt nằm ở mục **Bản web** bên trái app:

- **Trên chính máy đó**: bấm link `http://127.0.0.1:8686` (mở sẵn, đã đăng nhập).
- **Điện thoại, máy khác cùng wifi**: bật «Cho điện thoại, máy khác cùng wifi vào», mở link
  `http://192.168.x.x:8686` hiện ra. Windows có thể hỏi cho phép qua tường lửa: chọn **Allow**.
- **Từ bất kỳ đâu qua internet**: bật «Vào từ bất kỳ đâu qua internet». Lần đầu app tải công cụ kết nối
  `cloudflared` của Cloudflare (miễn phí, không cần tài khoản) và hiện link dạng
  `https://xxx.trycloudflare.com`. Link này đổi mỗi lần mở app.
- **Địa chỉ cố định với tên miền riêng** (ví dụ `pick.tenmien.vn`), không cần thuê máy chủ:
  1. Tạo tài khoản Cloudflare (gói Free), thêm tên miền, đổi nameserver ở nơi mua tên miền theo hướng dẫn.
  2. Vào **Zero Trust → Networks → Tunnels → Create a tunnel** (loại Cloudflared), đặt tên, chép mã
     trong lệnh cài (đoạn dài sau `--token`, hoặc dán cả lệnh cũng được).
  3. Ở bước **Public Hostname**: Subdomain `pick`, Domain là tên miền của bạn, Service `HTTP`,
     URL `localhost:8686`.
  4. Trong app, mở «Địa chỉ cố định», điền `pick.tenmien.vn`, dán mã tunnel, bấm **Lưu**, rồi bật
     «Vào từ bất kỳ đâu qua internet».

Mọi trình duyệt đều phải nhập **mật khẩu** hiện trong app (trừ khi mở bằng link trong app). Nhập sai 5 lần
phải đợi 1 phút; bấm **Đổi** để tạo mật khẩu mới và đăng xuất mọi nơi. Ai có mật khẩu là điều khiển
được máy này, nên chỉ đưa cho người tin cậy.

## Cài đặt

Bộ cài được build tự động bằng GitHub Actions (tab **Actions** → **Đóng gói Windows và Mac** → tải
`Son-Vu-Media-windows` hoặc `Son-Vu-Media-macos`). Gắn tag `v0.1.0` thì bộ cài lên mục **Releases**.

- Đổi tên (12/2026): app nay tên **Son Vu Media** (trước là «SonVu Raw Pick»). Bộ cài mới cài vào thư mục mới
  `%LOCALAPPDATA%\Son Vu Media` nên không tự thay bản cũ: gỡ «SonVu Raw Pick» trong Settings → Apps rồi cài bản mới.
  Dữ liệu (phiên, AI đã học, màu đã học) nằm ở `%LOCALAPPDATA%\vn.sonvumedia.rawpick`, gỡ bản cũ không mất.
- Windows 10/11: chạy file `.exe`. Bộ cài chưa ký số nên Windows có thể hiện «Windows protected your PC»:
  bấm **More info** → **Run anyway**. Bộ cài tự cài WebView2 nếu máy chưa có.
- macOS 10.15 trở lên (Intel và Apple Silicon): mở `.dmg`, kéo vào Applications. Lần đầu bấm chuột phải
  → **Open** vì ứng dụng chưa ký với Apple.

## Dành cho người phát triển

```
scripts/fetch-models.sh               # tải mô hình YuNet vào models/
cargo test -p rawpick-core            # kiểm thử lõi
cargo run --release -p rawpick-core --bin rawpick -- cull "/đường/dẫn/thư-mục" --model models/face_detection_yunet_2023mar.onnx --dry-run
cd app && npx @tauri-apps/cli@2 dev   # chạy ứng dụng (Linux cần libwebkit2gtk-4.1-dev)
```

- `core/`: thư viện Rust: đọc RAW/EXIF (`exif.rs`, `preview.rs`), đo chất lượng (`metrics.rs`),
  khuôn mặt (`faces.rs`), quyết định (`cull.rs`), học (`learn.rs`), tuỳ chọn và gợi ý (`options.rs`),
  xuất (`export.rs`), chép thẻ (`ingest.rs`), quy trình (`pipeline.rs`), và công cụ dòng lệnh `rawpick`.
- `app/`: ứng dụng Tauri 2 (`src-tauri/`) và giao diện HTML/JS thuần (`ui/`).
