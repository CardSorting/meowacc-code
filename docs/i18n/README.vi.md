<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v2.1.0] -->
# HEAV3NS-MICRO — Điều khiển AI ngay trên máy tính của bạn, Không còn "thuế đám mây"

<div align="center">

```text
██╗  ██╗███████╗ █████╗ ██╗   ██╗██████╗ ███╗   ██╗███████╗      ███╗   ███╗██╗ ██████╗██████╗  ██████╗
██║  ██║██╔════╝██╔══██╗██║   ██║╚════██╗████╗  ██║██╔════╝      ████╗ ████║██║██╔════╝██╔══██╗██╔═══██╗
███████║█████╗  ███████║██║   ██║ █████╔╝██╔██╗ ██║███████╗█████╗██╔████╔██║██║██║     ██████╔╝██║   ██║
██╔══██║██╔══╝  ██╔══██║╚██╗ ██╔╝ ╚═══██╗██║╚██╗██║╚════██║╚════╝██║╚██╔╝██║██║██║     ██╔══██╗██║   ██║
██║  ██║███████╗██║  ██║ ╚████╔╝ ██████╔╝██║ ╚████║███████║      ██║ ╚═╝ ██║██║╚██████╗██║  ██║╚██████╔╝
╚═╝  ╚═╝╚══════╝╚═╝  ╚═╝  ╚═══╝  ╚═════╝ ╚═╝  ╚═══╝╚══════╝      ╚═╝     ╚═╝╚═╝ ╚═════╝╚═╝  ╚═╝ ╚═════╝
```

### Buồng lái Phẫu thuật Nguyên bản cho Kỹ thuật Phần mềm AI • `$0` mãi mãi trên VS Code & CLI • 0% phụ phí Token

[![Phát hành](https://img.shields.io/badge/Ph%C3%A1t_h%C3%A0nh-v1.1.26-0969da.svg?style=flat-square)](../../Cargo.toml)
[![Kiểm thử đã xác minh](https://img.shields.io/badge/Ki%E1%BB%83m_th%E1%BB%AD-576_%C4%90%E1%BA%A1t-2ea44f.svg?style=flat-square)](#-điều-bạn-thực-sự-cảm-nhận-tốc-độ--độ-an-toàn-đã-kiểm-chứng)
[![Kiến trúc](https://img.shields.io/badge/Ki%E1%BA%BFn_tr%C3%BAc-97.01%25_Sovereign-22d3ee.svg?style=flat-square)](#-dành-cho-maintainer-kiến-trúc-sạch-trong-5-phút)
[![Phụ phí Token](https://img.shields.io/badge/Ph%E1%BB%A5_ph%C3%AD_Token-0%25_M%C3%A3i_m%C3%A3i-ec4899.svg?style=flat-square)](#-hai-cánh-cửa-một-động-cơ-dành-cho-lập-trình-viên-đội-ngũ--các-bên-liên-quan)
[![Giấy phép](https://img.shields.io/badge/Gi%E1%BA%A5y_ph%C3%A9p-Apache_2.0-blue.svg?style=flat-square)](../../LICENSE)

<p align="center">
  <b>Chưa từng dùng buồng lái lập trình AI bao giờ? Hãy bắt đầu ngay tại đây.</b><br/>
  <b>HEAV3NS-MICRO</b> cho phép AI đọc dự án của bạn, phác thảo bản sửa đổi bằng bút chì trước khi chạm vào tệp thật, hoàn tác mọi sai sót chỉ với một cú nhấp chuột, và thậm chí điều khiển các ứng dụng máy tính một cách an toàn — chạy nguyên bản ngay trên <b>chính máy tính của bạn</b> với <b>65+ nhà cung cấp AI</b>, các mô hình cục bộ miễn phí, và <b>gói ChatGPT, Claude hoặc Gemini mà bạn đã trả tiền sẵn</b>, với <b>0% phụ phí mãi mãi</b>.
</p>

<p align="center">
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.ja-JP.md">日本語</a> ·
  <a href="README.vi.md">Tiếng Việt</a> ·
  <a href="README.id.md">Bahasa Indonesia</a> ·
  <a href="README.ko-KR.md">한국어</a> ·
  <a href="README.es-419.md">Español</a> ·
  <a href="README.pt-BR.md">Português</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.uk.md">Українська</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.hi.md">हिन्दी</a> ·
  <a href="README.tr.md">Türkçe</a> ·
  <a href="README.it.md">Italiano</a> ·
  <a href="README.pl.md">Polski</a> ·
  <a href="README.ar.md">العربية</a> ·
  <a href="README.ca.md">Català</a>
</p>

</div>

---

## 🧭 Bắt đầu từ việc bạn đang cần làm

Bạn không cần đọc trang này như một cuốn sách hướng dẫn. Hãy đi thẳng tới phần quan trọng nhất với bạn ngay lúc này:

| Bạn là ai / Bạn muốn làm gì | Đi thẳng tới đây | Thời gian |
| :--- | :--- | :---: |
| **Hoàn toàn mới với AI coding agent** — *"Giải thích dễ hiểu xem công cụ này làm được gì."* | [Vì sao chúng tôi xây dựng (Sứ mệnh & Hy vọng)](#-sứ-mệnh--hy-vọng-vì-sao-dự-án-này-ra-đời) → [Xem 5 hoạt ảnh trực quan](#-xem-cách-hoạt-động-trong-60-giây-không-cần-thuật-ngữ-chuyên-ngành) | 2 phút |
| **Lập trình viên** — *"Cho tôi dùng thử miễn phí không cần API key và xem nó hơn gì các công cụ khác."* | [Dùng thử trong 30 giây](#-dùng-thử-trong-30-giây-không-cần-api-key) · [Tiêu chuẩn ngành vs. Chiến lược của chúng tôi](#-tiêu-chuẩn-ngành-hiện-nay-vs-chiến-lược-của-chúng-tôi) | 1 phút |
| **Nhà sáng lập, Quản lý hoặc Bên liên quan** — *"Cho tôi xem bài toán chi phí, bảo mật và lộ trình phát triển."* | [Hai cánh cửa, Một động cơ](#-hai-cánh-cửa-một-động-cơ-dành-cho-lập-trình-viên-đội-ngũ--các-bên-liên-quan) · [Cột mốc & Lộ trình 4 chân trời](#-các-cột-mốc-đã-hoàn-thành--bốn-chân-trời-phía-trước) | 3 phút |
| **Maintainer hoặc Người đóng góp** — *"Cho tôi xem mã nguồn giữ sạch bằng cách nào và cách chạy kiểm thử."* | [Phòng lab 5 phút cho Maintainer](#-dành-cho-maintainer-kiến-trúc-sạch-trong-5-phút) · [Tốc độ & Độ an toàn đã kiểm chứng](#-điều-bạn-thực-sự-cảm-nhận-tốc-độ--độ-an-toàn-đã-kiểm-chứng) | 5 phút |

---

## 🎯 Sứ mệnh & Hy vọng: Vì sao dự án này ra đời

> [!IMPORTANT]
> **Sứ mệnh của chúng tôi:** Trao cho mọi nhà xây dựng, đội ngũ và maintainer mã nguồn mở một **buồng lái nhanh, điềm tĩnh, có thể hoàn tác và thuộc quyền sở hữu của chính người dùng** cho kỹ thuật phần mềm tự chủ — chạy nguyên bản trên phần cứng của chính bạn, **không phình to trình duyệt**, **không phụ phí token**, và **khả năng phán đoán của con người luôn nắm quyền điều khiển**.

### Vấn đề mà ai cũng đang gặp phải hôm nay

Các mô hình AI đã vượt qua một cột mốc lịch sử: giờ đây chúng có thể đọc toàn bộ kho mã nguồn, viết tính năng mới, sửa lỗi, chạy kiểm thử và nhấp chuột qua các ứng dụng thực tế chỉ trong vài giây.

Tuy vậy, phần lớn công cụ lập trình AI vẫn buộc bạn phải đánh đổi một cách đầy khó chịu:
- **Các tab trình duyệt nặng nề** ngốn hàng gigabyte RAM trong khi vẫn bắt bạn trông chừng từng dòng thay đổi.
- **Trả tiền hai lần:** tốn `$20–$49/ghế/tháng` cho một lớp vỏ trình soạn thảo *chồng lên* gói ChatGPT, Claude hoặc API mà bạn đã trả tiền sẵn — thường kèm theo phụ phí token ẩn.
- **Nỗi bất an âm ỉ:** luôn nơm nớp lo rằng câu lệnh tiếp theo của AI sẽ ghi đè lên tệp chưa lưu, đốt sạch `$40` trong một vòng lặp vô tình, bấm nhầm nút trên màn hình, hoặc đọc mất bí mật trong tệp `.env` của bạn.

### Điều chúng tôi kỳ vọng dự án này sẽ trở thành

**`HEAV3NS-MICRO`** được xây dựng từ một niềm tin giản dị: **trí tuệ phần mềm phải thuộc về chính những người đang xây dựng phần mềm, chứ không phải một bên trung gian đám mây cho thuê.**

Chúng tôi hy vọng nền tảng này sẽ góp phần mở ra một kỷ nguyên xây dựng phần mềm điềm tĩnh hơn, tinh xảo hơn, nơi mà:
1. **Máy tính của bạn là căn cứ chính.** Được biên dịch hoàn toàn bằng Rust thuần và Swift/AppKit nguyên bản trên macOS, mọi thứ chạy cục bộ ngay trên phần cứng của bạn — nhanh, êm, và thậm chí có khả năng chạy **ngoại tuyến 100%** với các mô hình AI cục bộ.
2. **Việc ủy quyền táo bạo trở nên an toàn tuyệt đối.** Mọi chỉnh sửa đều bắt đầu bằng bản nháp bút chì trước khi ghi xuống ổ đĩa, mỗi bước đều có điểm khôi phục chỉ với một cú nhấp (ngay cả khi không dùng Git), và năm chốt an toàn vật lý đứng chắn giữa sai sót của AI với dữ liệu riêng tư của bạn.
3. **Công cụ tốt sẽ nhân lên tay nghề của bạn thay vì trói buộc bạn.** Bắt đầu miễn phí mãi mãi ngay trong VS Code hoặc terminal (`MEOWACC-VS` Classic), cắm bất kỳ nhà cung cấp nào trong **65+ nhà cung cấp** hoặc các gói AI hiện có của bạn với **0% phụ phí**, và chỉ nâng cấp lên buồng lái Mac nguyên bản khi bạn cần tốc độ đa cửa sổ cùng các bầy agent chạy song song.

![Hai cánh cửa, Một động cơ Sovereign — Classic ($0 trên VS Code) và Native Mac ($8/mo) hội tụ vào lõi Rust HEAV3NS-MICRO trên 65+ nhà cung cấp với 0% phụ phí](../visuals/heav3ns_two_doors_cockpit_hero_v1.jpg)

---

## 🎬 Xem cách hoạt động trong 60 giây (Không cần thuật ngữ chuyên ngành)

Nếu bạn chưa từng dùng autonomous coding agent bao giờ, hãy quên hết các từ khóa kỹ thuật đi. Mọi thứ `HEAV3NS-MICRO` làm gói gọn trong **năm ý tưởng an toàn và tốc độ đời thường** mà bạn có thể xem chuyển động ngay bên dưới.

![Vòng lặp vận hành Buồng lái Phẫu thuật — Núm vặn Tư thế 5 nấc, Băng cassette hoàn tác SHA-256 REWIND, và Bầy 4 Pod bên trong vùng cách ly Seatbelt](../visuals/heav3ns_surgical_cockpit_story_v1.jpg)

### 1. Phác thảo bằng bút chì trước. Hoàn tác mọi thứ chỉ với một cú nhấp.
**Thực tế hiện nay:** Hầu hết công cụ AI ghi thẳng lên tệp thật của bạn. Nếu có sự cố xảy ra trong một thư mục lộn xộn (hoặc thư mục không có Git), việc gỡ rối hậu quả hoàn toàn do bạn gánh.
**Ở đây thì khác:** Bạn chọn mức độ tự do cho phép AI hành động (`Chỉ xem`, `Hỏi trước`, `Xem trước bản sửa`, hoặc `Tự động`). Mọi thay đổi được phác thảo trước trên một **tờ giấy nháp bút chì** để bạn soi kỹ phần khác biệt trước khi lưu — và một **ảnh chụp Cỗ máy Thời gian** tự động cho phép bạn tua ngược cả tệp lẫn trạng thái hội thoại chỉ với một cú nhấp.

![Hoạt ảnh Phác thảo bằng bút chì trước và Hoàn tác mọi thứ chỉ với một cú nhấp](../visuals/01_pencil_first_instant_undo_v2.0.0.gif)

### 2. Tác vụ nhanh không bao giờ phải chờ tác vụ chậm (Nhanh hơn `3.65×`)
**Thực tế hiện nay:** Các agent ngây thơ chạy từng bước một giống như cảnh kẹt xe trên một làn đường duy nhất — ba tác vụ đọc tệp nhanh phải đứng chôn chân chờ một tác vụ sửa tệp chậm. Hoặc tệ hơn, nhiều bot chạy song song cùng sửa một tệp khiến tệp bị hỏng.
**Ở đây thì khác:** Các tác vụ chỉ đọc phóng vọt trên **nhiều làn cao tốc song song**, trong khi các tác vụ sửa tệp xếp hàng gọn gàng trên **một làn ghi có khóa duy nhất** — rút ngắn bài đo đa bước thực tế từ `190 ms` xuống chỉ còn `52 ms` (**nhanh hơn `3.65×`**) mà hoàn toàn không xung đột tệp.

![Hoạt ảnh Tác vụ nhanh không bao giờ phải chờ tác vụ chậm](../visuals/02_fast_lanes_no_traffic_jam_v2.0.0.gif)

### 3. Nhìn kỹ hai lần trước khi nhấp — Và bạn luôn nắm giữ tay lái
**Thực tế hiện nay:** Các kịch bản tự động hóa màn hình thông thường chụp ảnh mất tới `~8.5 s` ì ạch, nhấp mù vào tọa độ cũ (bấm nhầm vào cửa sổ bật lên), hoặc giành giật quyền điều khiển con chuột của chính bạn.
**Ở đây thì khác:** Thị giác màn hình nguyên bản trên macOS đọc cấu trúc giao diện trực tiếp chỉ trong **`13.45 ms`**, kiểm tra xem nút bấm có bị hộp thoại nào che khuất không *trước khi* nhấp, xác nhận nút đó thực sự đã đổi trạng thái *sau khi* nhấp, và **tạm dừng ngay lập tức vào khoảnh khắc bạn chạm vào chuột hay bàn phím**.

![Hoạt ảnh Nhìn kỹ hai lần trước khi nhấp và Luôn nắm giữ tay lái](../visuals/03_look_twice_keep_the_wheel_v2.0.0.gif)

### 4. Không bao giờ trả tiền hai lần cho cùng một ngữ cảnh — Không bao giờ sập giữa chừng
**Thực tế hiện nay:** Ở các tác vụ dài, công cụ AI gửi lại hàng trang lịch sử cũ ở mỗi lượt — khiến hóa đơn token vọt lên trời (đốt tới `$47`) — rồi sập hoàn toàn nếu API chạm giới hạn tốc độ hoặc hết hạn mức.
**Ở đây thì khác:** Các **dấu trang bộ nhớ** thông minh giữ ngữ cảnh cũ trong bộ nhớ đệm (giảm chi phí mô hình hóa cho tác vụ điều khiển màn hình đa bước tới **`~94%`**). Nếu API trả phí chạm giới hạn giữa chừng, cơ chế chuyển mạch tự động sẽ chuyển mượt sang **gói ChatGPT/Claude `$0` sẵn có** hoặc **Ollama cục bộ** để tác vụ chạy trọn vẹn mà không mất một câu nào.

![Hoạt ảnh Không bao giờ trả tiền hai lần cho ngữ cảnh và Không bao giờ sập giữa chừng](../visuals/04_bookmark_memory_zero_crash_switch_v2.0.0.gif)

### 5. Năm chốt an toàn độc lập bảo vệ máy tính của bạn
**Thực tế hiện nay:** Nhiều công cụ agent chỉ *nhờ AI một cách lịch sự* đừng xóa cơ sở dữ liệu hay đọc mật khẩu `.env` — trong khi lại trao cho nó một terminal không hề có rào chắn.
**Ở đây thì khác:** Ngay cả khi AI đoán sai, **năm chốt chặn độc lập được cưỡng chế bởi Rust và macOS** sẽ chặn đứng ngay lập tức (chặn chuyển hướng ngầm, xóa dữ liệu production/DB, vượt rào sandbox, rò rỉ bí mật, và vòng lặp mất kiểm soát) trong khi các nút **Tạm dừng / Dừng / Hoàn tác** của bạn luôn phản hồi tức thì (`0 ms`).

![Hoạt ảnh Năm chốt an toàn độc lập bảo vệ máy tính của bạn](../visuals/05_five_safety_locks_your_computer_v2.0.0.gif)

### 🧠 Năm lời hứa đơn giản dễ nhớ

1. **Không thứ gì chạm vào ổ đĩa khi bạn chưa đồng ý** — xem trước bằng bút chì, lưu an toàn, hoàn tác bất cứ lúc nào.
2. **Đọc nhanh song song, ghi có khóa chặt** — tốc độ song song mà không tranh chấp dữ liệu.
3. **Không phụ phí token, mãi mãi** — dùng bất kỳ ai trong **65+ nhà cung cấp AI**, mô hình cục bộ miễn phí hoặc gói hiện có của bạn.
4. **Con trỏ chuột luôn thuộc về bạn** — tự động hóa màn hình kiểm tra hai lần và nhường quyền ngay lập tức khi bạn di chuyển.
5. **Hàng rào cấp hệ điều hành thực thụ, không phải lời nhắc lịch sự** — bảo mật được thực thi bằng mã Rust biên dịch và macOS Seatbelt.

<details>
<summary>📖 <b>Tò mò muốn biết tên gọi kỹ thuật của từng cơ chế bên dưới? (Từ điển thuật ngữ tùy chọn)</b></summary>
<br/>

| Khái niệm dễ hiểu | Tên gọi trong mã nguồn | Nơi lưu trú |
| :--- | :--- | :--- |
| **Núm vặn quyền tự chủ (`Shift+Tab`)** | `ExecutionPosture` (`Plan`, `Ask`, `AcceptEdits`, `AutoReview`, `FullAccess`) | [`src/domain/`](../../src/domain/) |
| **Tờ nháp bút chì (`/vfs`, `/diff`)** | `SessionVfs` (Lớp phủ trên RAM kèm kiểm tra hash gốc trước `/commit`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Hoàn tác Cỗ máy Thời gian (`/undo`, `/restore`)** | `REWIND` (Kho lưu trữ SHA-256 `WorkspaceSnapshotCas` + `ArenaAllocator` 16-MiB) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Nhìn cấu trúc trước khi sửa** | `SPIDER` (Cây cú pháp AST, quy tắc import, bố cục UI & phát hiện hộp thoại) | [`src/plumbing/`](../../src/plumbing/) |
| **Trí nhớ thao tác dài hạn & Hàng đợi siêu tốc** | `BROCCOLI` (Bộ nhớ quy trình đã hiệu chuẩn + `BroccoliJobQueue` 4-heap bền bỉ) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Nhìn kỹ trước & sau khi nhấp chuột** | `Wrapper A` (vùng bấm/che khuất/quyền thuê desktop) + `Wrapper B` (bằng chứng đổi trạng thái) | [`src/core/`](../../src/core/) |
| **Lá chắn lệnh phá hoại & Production** | `TITAN-FIREWALL` + macOS `sandbox-exec` Seatbelt + HTTP `Policy::none()` | [`src/plumbing/`](../../src/plumbing/) |
| **Ngữ cảnh đánh dấu & Chuyển mạch dự phòng `$0`** | KV Cache cuộn 4 điểm ngắt + Gấp nếp trễ Hysteresis + Chuyển mạch gói xác thực | [`src/infrastructure/`](../../src/infrastructure/) |
| **Quy tắc thư mục 5 tầng sạch sẽ** | Joyzoning 5 vùng (`PLUMBING → DOMAIN ← INFRASTRUCTURE ← CORE ← UI`) | [`src/`](../../src/) |

</details>

---

## 🌍 Tiêu chuẩn ngành hiện nay vs. Chiến lược của chúng tôi

Vì sao phải xây dựng một động cơ mới từ đầu bằng Rust và Swift thay vì tung ra thêm một tiện ích mở rộng trình duyệt hay lớp vỏ đám mây? Bởi vì **chiến lược nền tảng bên dưới quyết định mọi trải nghiệm của bạn — tốc độ, giá cả, quyền riêng tư và độ tin cậy.**

![Lớp vỏ đám mây vs. Phần cứng của chính bạn — So sánh các hệ thống trình duyệt ăn thuế đám mây cồng kềnh với buồng lái Rust và Apple Silicon nguyên bản](../visuals/heav3ns_industry_comparison_v2.0.0.jpg)

### So sánh chiến lược sản phẩm và kỹ thuật của chúng tôi

| Câu hỏi thường ngày | Tiêu chuẩn ngành phổ biến *(IDE Electron tính phí theo ghế & VM Agent đám mây)* | Chiến lược của chúng tôi trong `HEAV3NS-MICRO` | Điều gì thay đổi cho bạn |
| :--- | :--- | :--- | :--- |
| **Chạy ở đâu?** | Trình soạn thảo Electron/Chromium nặng nề hoặc máy ảo đám mây đi thuê | **Động cơ Rust thuần + buồng lái Swift/AppKit nguyên bản macOS** ngay trên máy bạn | Khởi động tức thì, không phình RAM trình duyệt, chạy ngoại tuyến với mô hình cục bộ |
| **Trả tiền thế nào?** | `$20–$49/ghế/tháng` cộng giới hạn credit mập mờ hoặc phụ phí token | **`$0` Classic mãi mãi** (VS Code + CLI), **`$8/mo` Native Mac**, **`$39/mo` trọn gói 15 ghế**, **0% phụ phí token** | Giữ nguyên gói AI đang dùng; các studio tiết kiệm tới **`$6,552/năm`** |
| **Nếu AI làm hỏng tệp thì sao?** | Sửa thẳng lên ổ đĩa; phụ thuộc vào `git checkout` (rắc rối khi thư mục bẩn hoặc chưa có Git) | **Xem nháp bút chì (`SessionVfs`) + Ảnh chụp Cỗ máy Thời gian SHA-256 `O(1)` (`REWIND`)** | Kiểm tra diff trước khi ghi xuống đĩa và quay lui gọn gàng ở mọi nơi |
| **Tác vụ dài diễn ra thế nào?** | Gửi lại cả đống lịch sử phình to mỗi lượt (vực thẳm `$47`); sập khi chạm giới hạn `402`/`429` | **Dấu trang bộ nhớ 4 điểm ngắt + gấp nếp trễ hysteresis + chuyển sang gói dự phòng `$0` giữa lượt** | Giảm **`-94%`** chi phí token CUA đa bước theo mô hình và không sập giữa chừng |
| **Nhấp nút trên màn hình ra sao?** | Script chậm `~8.5 s` bắn tọa độ mù và giành chuột với bạn | **Thị giác màn hình macOS nguyên bản `13.45 ms` + xác minh hai lần + nhường quyền tức thì cho người dùng** | Đọc màn hình **nhanh hơn `~600×`** và chấm dứt vòng lặp nhấp mù |
| **Máy tính được bảo vệ thế nào?** | Nhắc nhở bằng system-prompt ("làm ơn đừng chạy `rm -rf`") kèm quyền shell mở toang | **5 chốt vật lý bằng Rust & macOS**: sandbox Seatbelt, `TITAN`, HTTP không chuyển hướng, lọc bí mật, cô lập mạng `--local-only` | An toàn không bao giờ phải trông chờ vào việc cầu mong mô hình AI cư xử ngoan ngoãn |

---

## 💼 Hai cánh cửa, Một động cơ: Dành cho Lập trình viên, Đội ngũ & Các bên liên quan

Chúng tôi tin rằng một công cụ tốt cho lập trình viên phải chứng minh được sự đáng tin **trước khi** hỏi đến một đồng nào — và không bao giờ giữ công việc của bạn làm con tin. Cả phiên bản Classic miễn phí lẫn buồng lái Native Mac được tài trợ theo mô hình thủ công đều chạy trên **cùng một động cơ Rust `HEAV3NS-MICRO` duy nhất**, chia sẻ 100% lịch sử, ảnh chụp hoàn tác và khóa API của bạn.

| Gói | Bề mặt sử dụng | Mức giá | Bạn nhận được gì |
| :--- | :--- | :---: | :--- |
| **`Classic` (`MEOWACC-VS`)** | Tiện ích VS Code + CLI mã nguồn mở | **`$0` mãi mãi** | Toàn bộ động cơ Rust `HEAV3NS-MICRO`, `/diff` nháp bút chì, hoàn tác tức thì `REWIND`, kiểm tra an toàn cấu trúc, mô hình miễn phí tích hợp, **0% phụ phí** qua 65+ nhà cung cấp. |
| **`Native` (`MEOWACC` Mac)** | Buồng lái Swift/AppKit macOS đã ký chứng thực | **`$8/mo` năm** (`$10/mo` tháng) | Mọi thứ của Classic + tốc độ nguyên bản macOS (không Electron), 4 Workspace Pod song song, **Bầy Agent** song song, **Auto-Review**, **Computer Use**, cập nhật Sparkle. |
| **`Small Studio`** | Giấy phép Tổ chức trọn gói (tối đa 15 ghế) | **`$39/mo` năm** (`$49/mo` tháng) | Buồng lái Native Mac cho cả đội ngũ (**`$2.60/ghế`** khi dùng hết), Swarm Radar dùng chung, Đội chuyên gia (Specialist Teams), quan sát chi tiêu & gói kiểm toán. |
| **`Enterprise`** | Bản Native toàn tổ chức (tối đa 250 ghế) | **`$249/mo` năm** (`$299/mo` tháng) | Mọi thứ của Small Studio (**`$1.00/ghế`** khi dùng hết), quản trị cô lập mạng `--local-only`, ghế kiểm toán viên Tài chính chỉ đọc & SLA ưu tiên. |

### Vì sao mức giá lại thấp đến vậy (Kinh tế học minh bạch hướng đến chất lượng thủ công)

Phần lớn AI IDE thu `$20–$49/ghế/tháng` vì họ phải thuê máy ảo đám mây hoặc gánh chi phí đốt tiền của quỹ đầu tư. Do **`HEAV3NS-MICRO` chạy trên chính chip của bạn** và không bao giờ bán lại token (`$0` chi phí VM đám mây, `$0` bán lại token), mức **`$8/mo` theo năm (`$10/mo` theo tháng)** đi thẳng vào việc tài trợ chứng thực Apple Developer, bảo trì 65 nhà cung cấp, và kỹ thuật độc lập không phình to.

| Bạn là ai | Chi phí hàng tháng với `HEAV3NS` | Chi phí AI IDE tính theo ghế thông thường | Bạn tiết kiệm mỗi năm |
| :--- | :--- | :--- | :---: |
| **Dev độc lập trên VS Code / CLI** | **`$20/mo`** *(Gói AI của bạn `$20` + Classic **`$0`**)* | `$40/mo` *(Gói AI `$20` + IDE `$20`)* | **`$240 / năm`** |
| **Phi công độc lập trên Native Mac** | **`$28/mo`** *(Gói AI của bạn `$20` + Native **`$8/mo`**)* | `$40/mo` *(Gói AI `$20` + IDE/Cloud VM `$20`)* | **`$144 / năm`** |
| **Startup 5 người** | **`$39/mo`** *(Small Studio trọn gói · `$7.80/ghế`)* | `$195/mo` *(`5 × $39/ghế/tháng`)* | **`$1,872 / năm`** |
| **Studio sản phẩm 15 người** | **`$39/mo`** *(Small Studio trọn gói · `$2.60/ghế`)* | `$585/mo` *(`15 × $39/ghế/tháng`)* | **`$6,552 / năm`** |

---

## 🗺️ Các cột mốc đã hoàn thành & Bốn chân trời phía trước

Chúng tôi phát hành các nền móng kỹ thuật có thể kiểm chứng trước tiên — đồng thời chia sẻ công khai tầm nhìn dài hạn để lập trình viên, maintainer và các bên liên quan nắm chính xác điều gì đang chạy tốt **ngay hôm nay** và nền tảng này sẽ **tiến tới đâu tiếp theo** (danh sách chi tiết tại [`ROADMAP.md`](../../ROADMAP.md)).

![Từ những gì đã phát hành hôm nay tới Bốn chân trời phía trước — Năm cột mốc nền móng đã kiểm chứng vươn qua bốn cánh cổng chân trời tương lai](../visuals/heav3ns_mission_horizons_v2.0.0.jpg)

### Đã phát hành & Kiểm chứng hôm nay (`v0.1.0` → `v1.1.26`)

| Cột mốc | Trạng thái | Giá trị thực tế mang lại cho người dùng |
| :--- | :---: | :--- |
| **1. Hoàn tác An toàn & Lõi Đảo ngược** | ✅ Đang hoạt động | Runtime Rust thuần, núm vặn tự chủ `Shift+Tab` 5 nấc, bản nháp bút chì `/vfs`, hoàn tác SHA-256 `O(1)` `REWIND`, và kiểm chứng ngoại tuyến không cần API key (`--flight`). |
| **2. 65+ Mô hình AI với 0% Phụ phí** | ✅ Đang hoạt động | Hỗ trợ trực tiếp OpenAI, Anthropic, Google Gemini, DeepSeek, Groq, OpenRouter, Ollama/vLLM cục bộ, và ChatGPT OAuth PKCE bằng Rust thuần — không thuế trung gian. |
| **3. Bầy Agent Nhanh & Hàng đợi Bền bỉ** | ✅ Đang hoạt động | Lập lịch đọc song song / ghi có rào chắn (DAG nhanh hơn `3.65×`), hàng đợi ưu tiên 4-heap bền bỉ (`66,805` tác vụ/giây), nhật ký CRC32 chống sập, và cách ly bảo mật 5 vòng. |
| **4. Buồng lái Native Mac & Thị giác Siêu nhanh** | ✅ Đang hoạt động | Ứng dụng desktop Swift/AppKit đã ký chứng thực (`172` tệp Swift nguyên bản), Multi-Bot Studio, thị giác màn hình macOS nguyên bản `13.45 ms`, thuê desktop liên tiến trình, và Ghi đè Thủ công tức thì. |
| **5. Lá chắn Chi phí Thông minh & MCP (`v1.1.26`)** | ✅ Đang hoạt động | Dấu trang bộ nhớ KV 4 điểm ngắt, gấp nếp trễ hysteresis (giảm `-94%` chi phí CUA theo mô hình), chuyển mạch dự phòng `$0` giữa lượt, tự phục hồi khi tràn ngữ cảnh khẩn cấp, và **29 công cụ MCP nguyên bản**. |

### Bốn chân trời phía trước (Lộ trình dài hạn của chúng tôi)

| Chân trời | Mục tiêu | Chúng tôi đang xây dựng gì tiếp theo & Vì sao nó quan trọng |
| :--- | :---: | :--- |
| **Chân trời I — Thị giác Màn hình 60 Hz Thời gian thực** | `v0.2.0` | Kết nối trực tiếp tới bộ đệm khung hình zero-copy `ScreenCaptureKit` của macOS và định vị ký tự quang học phần cứng (nhận thức-tới-hành động toàn màn hình `< 16.6 ms`) cùng liên kết MCP hai chiều đầy đủ để mọi công cụ hay trình soạn thảo đều cắm vào được. |
| **Chân trời II — Phân nhánh Du hành Thời gian & Truy vết Mã-tới-Điểm ảnh** | `v0.3.0` | Liên kết mọi nút bấm trên màn hình thẳng về đúng dòng mã nguồn đã vẽ ra nó — và cho phép các agent song song **phân nhánh 3 vũ trụ du hành thời gian cô lập**, thử nghiệm đồng thời các hướng sửa đối nghịch, rồi chỉ hợp nhất nhánh chiến thắng đã được kiểm chứng. |
| **Chân trời III — Kỹ năng Tự học & Kiểm chứng Đỏ-Xanh** | `v0.4.0` | Biến mọi chướng ngại khó nhằn mà agent giải quyết được thành một kỹ năng tái sử dụng được kiểm thử tự động và kiểm tra bảo mật để chia sẻ giữa các dự án — đồng thời ghép cặp mọi agent viết mã với một kiểm thử viên đối kháng độc lập trước khi bất cứ thứ gì được commit. |
| **Chân trời IV — Trí tuệ Lai Cục bộ + Tiên phong** | `v1.0.0` | Chạy nhận thức tức thì, kiểm soát an toàn và các bài kiểm tra nhanh ngay trên Neural Engine của Apple Silicon trên máy Mac với chi phí `$0`, đồng thời chỉ dành các mô hình tiên phong cho những đột phá kiến trúc chuyên sâu — giữ cho mọi kho mã nguồn luôn khỏe mạnh và tự chủ liên tục. |

---

## 📊 Điều bạn thực sự cảm nhận: Tốc độ & Độ an toàn đã kiểm chứng

Thay vì bắt bạn tin vào lời quảng cáo, mọi con số dưới đây đều được **đo trực tiếp trên một chiếc laptop phổ thông** bằng các câu lệnh tích hợp sẵn với **không một API key nào**:

![Điều bạn thực sự cảm nhận — Kiểm chứng ngay trên laptop của bạn: tác vụ song song nhanh hơn 3.65x, thị giác màn hình nguyên bản 13.45 ms, 0% phụ phí qua 65+ nhà cung cấp, và 576/576 bài kiểm thử đạt](../visuals/heav3ns_verified_speed_safety_v2.0.0.jpg)

| Điều bạn cảm nhận hàng ngày | Thông số đã kiểm chứng (`v1.1.26`) | Cách bạn tự kiểm chứng |
| :--- | :--- | :--- |
| **Quy trình đa bước mượt mà** | **`52 ms` so với `190 ms` (nhanh hơn `3.65×`)** với chuỗi kiểm toán hợp lệ 100% | `heav3ns-micro work-bench --items 6` |
| **Thị giác màn hình gần như tức thì** | **Quan sát AX ổn định `13.45 ms`** (kiểm tra cửa sổ tiền cảnh `0.06 ms` so với script `~8.5 s`) | Tích hợp sẵn trong cầu nối CUA macOS nguyên bản |
| **Chi phí phụ trợ an toàn gần như vô hình** | **`5.49M` lượt kiểm tra ngân sách/giây** · **`66,805` tác vụ hàng đợi/giây** · **`14,095` khung nhật ký bền bỉ/giây** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` |
| **Độ tin cậy vững như bàn thạch** | **`576` bài test Rust đạt (`0` lỗi)** · **`5/5` bài kiểm tra bay ngoại tuyến** | `cargo test --lib --quiet && heav3ns-micro --flight` |
| **Không suy thoái kiến trúc** | **`97.01%` Ổn định Sovereign · `100.0%` Sạch sẽ** trên `797` tệp (`0` vòng lặp phụ thuộc) | Được kiểm chứng liên tục bởi bộ linter kiến trúc của chúng tôi |

---

## 🚀 Dùng thử trong 30 giây (Không cần API Key)

### 1. Cài đặt trong 10 giây

| Cách bạn muốn cài đặt | Câu lệnh | Phù hợp nhất cho |
| :--- | :--- | :--- |
| **Trình cài một dòng** | `curl -fsSL https://raw.githubusercontent.com/CardSorting/HEAV3NS-MICRO/main/bin/install.sh \| sh` | Cài đặt nhanh nhất (`--app` sẽ cài thêm ứng dụng Mac) |
| **Homebrew (macOS)** | `brew install --cask` [`packaging/homebrew/heav3ns-code.rb`](../../packaging/homebrew/heav3ns-code.rb) | Quản lý cập nhật macOS & gỡ cài đặt gọn gàng |
| **Đóng gói Ứng dụng Mac (DMG)** | `npm run release:dmg` → [`bin/release-app.mjs`](../../bin/release-app.mjs) | Bản dựng desktop Swift/AppKit nguyên bản đã ký chứng thực |
| **Cargo (Từ mã nguồn)** | `cargo install --path .` | Lập trình viên Rust, Linux & người đóng góp |

### 2. 3 câu lệnh đầu tiên của bạn

| Bước | Mục tiêu | Câu lệnh | Điều gì diễn ra |
| :---: | :--- | :--- | :--- |
| **1** | **Lái thử không cần API key** | `heav3ns-micro demo` | Dẫn bạn qua quy trình nháp bút chì an toàn, `/diff`, và `/undo` tức thì — không cần tài khoản hay API key |
| **2** | **Kết nối bất kỳ AI nào bạn thích** | `heav3ns-micro init` | Chọn từ **65+ nhà cung cấp**, Ollama cục bộ (`$0`), hoặc đăng nhập bằng gói ChatGPT của bạn |
| **3** | **Mở buồng lái của bạn** | `heav3ns-micro` *(hoặc `cd native && swift run`)* | Khởi chạy buồng lái terminal tương tác hoặc ứng dụng AppKit nguyên bản trên macOS |

### 3. Tiến bộ theo nhịp độ của riêng bạn (Thang tiếp cận 4 giai đoạn)

```mermaid
flowchart LR
  S1["1. Thử ngoại tuyến (demo · --flight)"] --> S2["2. Chỉ xem (Shift+Tab -> Plan · /context)"]
  S2 --> S3["3. Xem trước & Hoàn tác (/vfs · /diff · /commit · /undo)"]
  S3 --> S4["4. Bầy Agent & Điều khiển Màn hình (/legion · /spatial · mcp)"]
```

| Khi bạn muốn… | Hãy nhấn hoặc gõ | Hãy hình dung nó như… |
| :--- | :--- | :--- |
| **Đổi mức độ tự do của AI** | `Shift+Tab` hoặc `/mode` | Vặn công tắc chiết áp an toàn 5 nấc |
| **Xem lượng token chính xác trước khi gửi** | `/context` hoặc `heav3ns-micro preview-request` | Kiểm tra đồng hồ nhiên liệu trước khi cất cánh |
| **Xem lại bản sửa nháp trước khi lưu** | `/vfs`, `/diff`, `/commit` | Soi kỹ bản phác thảo bút chì trước khi tô mực |
| **Hoàn tác một lượt ngay lập tức** | `/undo` hoặc `/restore` | Bấm nút tua ngược của cỗ máy thời gian |
| **Đổi mô hình AI giữa cuộc hội thoại** | `/models` hoặc `heav3ns-micro providers` | Thay động cơ ngay giữa chuyến bay với 0% phụ phí |
| **Chạy trợ thủ song song hoặc điều khiển desktop** | `/legion`, `/spatial`, `heav3ns-micro mcp` | Điều động tổ chuyên gia hoặc đôi tay đeo găng bảo hộ |
| **Kiểm tra sức khỏe hệ thống & dọn dung lượng** | `heav3ns-micro doctor` · `heav3ns-micro sweep --dry-run` | Chạy kiểm tra tiền bay trong 1 giây |

---

## 🧰 Dành cho Maintainer: Kiến trúc sạch trong 5 phút

Dù bạn muốn kiểm toán cách động cơ vận hành hay gửi PR đầu tiên, mã nguồn (`552` mô-đun Rust + `172` mô-đun Swift) được tổ chức như một **căn bếp vận hành bài bản**, nơi mỗi khu vực có một nhiệm vụ rõ ràng và không bao giờ lấn sang làn của khu vực khác:

```mermaid
flowchart TD
    UI["Phòng ăn · src/ui/ (50 Rust) & native/ (172 Swift) — CLI, Ứng dụng Mac Nguyên bản, Stdio & MCP"]
    CORE["Bếp trưởng · src/core/ (180 Rust) — Vòng lặp Lượt, Bộ lập lịch Wavefront, Chuyển mạch dự phòng, Bầy Agent & CUA"]
    DOMAIN["Sách công thức · src/domain/ (140 Rust) — Quy tắc thuần, Kiểu dữ liệu & Cổng giao diện (0% I/O Đĩa/Mạng)"]
    INFRA["Bếp nấu & Kho · src/infrastructure/ (106 Rust) — HTTP, OAuth, Kho Hoàn tác, WAL Hàng đợi & macOS IPC"]
    PLUMBING["Dao thớt & Sơ chế · src/plumbing/ (74 Rust) — Bộ phân tích phi trạng thái, Toán học, Seatbelt & Quy tắc An toàn"]

    UI -->|"lệnh & ý định người dùng"| CORE
    CORE -->|"điều phối hợp đồng thuần"| DOMAIN
    INFRA -->|"triển khai các cổng domain"| DOMAIN
    CORE --> PLUMBING
    INFRA --> PLUMBING
```

### Bản đồ 10 giây "Code của tôi nên đặt ở đâu?"

```mermaid
flowchart LR
    New["Code mới hoặc Bản sửa"] --> Q1{"Toán thuần, bộ phân tích,<br/>hay quy tắc an toàn?"}
    Q1 -- "Có" --> P["src/plumbing/<br/>(phi trạng thái, 0 import ngược lên)"]
    Q1 -- "Không" --> Q2{"Kiểu dữ liệu thuần hay<br/>hợp đồng giao diện (0% I/O)?"}
    Q2 -- "Có" --> D["src/domain/<br/>(<= 3 struct mỗi tệp)"]
    Q2 -- "Không" --> Q3{"Đĩa, HTTP, OAuth,<br/>WAL, hay macOS IPC?"}
    Q3 -- "Có" --> I["src/infrastructure/<br/>(triển khai cổng domain)"]
    Q3 -- "Không" --> Q4{"Luồng xử lý, cache,<br/>chuyển mạch, hay logic bầy agent?"}
    Q4 -- "Có" --> C["src/core/<br/>(giao tiếp qua cổng domain)"]
    Q4 -- "Không" --> U["src/ui/ hoặc native/<br/>(CLI · MCP · Ứng dụng Mac)"]
```

### 5 bài thực hành không cần API Key (Tự mình kiểm chứng mọi cam kết trên máy)

| # | Điều bạn sẽ tự chứng minh | Câu lệnh cần chạy | Kết quả bạn sẽ thấy |
| :---: | :--- | :--- | :--- |
| **1** | **Độ tin cậy đầu-cuối ngoại tuyến** | `heav3ns-micro --flight` | `5/5 PASS (100%)`: sửa đổi đa bước, tự phục hồi tham số sai, thử lại & hủy bỏ |
| **2** | **Bản nháp bút chì an toàn & hoàn tác tức thì** | `heav3ns-micro demo` | Hướng dẫn tương tác từng bước qua các công cụ, `/diff` và quay lui không cần API key |
| **3** | **Tốc độ song song 3.65× + an toàn kiểm toán** | `heav3ns-micro work-bench --items 6` | `52 ms` wavefront so với `190 ms` xếp hàng chờ + phục hồi lỗi (`auditChainHealthy: true`) |
| **4** | **An toàn dưới ngưỡng micro-giây & tốc độ hàng đợi** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` | `66,805` lượt xếp hàng/giây, `5.49M` phép kiểm tra ngân sách/giây, `14,095` khung WAL CRC32 bền bỉ/giây |
| **5** | **Toàn bộ bộ kiểm thử đơn vị & đối kháng Rust** | `cargo test --lib --quiet` | **`576 passed, 0 failed`** bao phủ mọi vòng an toàn, chuyển mạch dự phòng và phục hồi sau sự cố |

### "Khoan — Sao nó lại chặn tôi?" (Bảng giải mã cơ chế bảo vệ thân thiện)

| Chuyện gì vừa xảy ra | Vì sao nó dừng lại (Để bảo vệ bạn) | Cách xử lý trong 1 bước |
| :--- | :--- | :--- |
| **Chỉnh sửa bị chặn ở chế độ `Plan`** | `Plan` là chế độ khám phá nghiêm ngặt "Chỉ nhìn, Không chạm" | Nhấn `Shift+Tab` để chuyển sang `Accept Edits` hoặc `Auto-Review` |
| **`.env` / `~/.ssh` / `~/.aws` bị chặn** | Lá chắn bí mật ngăn thông tin nhạy cảm rời khỏi máy của bạn | Tự xem tệp bí mật ở máy cục bộ hoặc truyền dữ liệu giả lập |
| **Bản sửa bị từ chối vì "Stale read"** | Tệp trên ổ đĩa đã thay đổi kể từ lần cuối AI đọc nó (không ghi đè bừa!) | Để AI đọc lại tệp mới nhất, hoặc chạy `/undo` nếu có thay đổi bất ngờ |
| **Đường dẫn ngoài dự án bị từ chối** | Cơ chế cách ly ngăn `../` hoặc symlink thoát ra ngoài workspace | Giữ các tệp mục tiêu bên trong thư mục workspace đang mở |
| **Lệnh nhấp màn hình báo không có thay đổi** | Xác minh hai lần phát hiện UI không phản hồi (ví dụ bị popup che) | Đóng hộp thoại đang chắn hoặc để agent tự phục hồi gọn gàng |

---

## 🧩 Cách mọi người áp dụng `HEAV3NS-MICRO` trong thực tế

| Ai đang áp dụng | Kịch bản hàng ngày | Cách chạy tốt nhất |
| :--- | :--- | :--- |
| **Nhà xây dựng độc lập & Indie** | Xây dựng tính năng và tái cấu trúc mã nhanh chóng mà không phải trả `$20+/tháng` cho lớp vỏ Electron | `MEOWACC-VS` Classic (`$0` trên VS Code) hoặc `heav3ns-micro` CLI |
| **Startup & Studio sản phẩm** | Trang bị cho 5–15 kỹ sư buồng lái nguyên bản siêu nhanh cùng bầy agent song song chỉ trên một hóa đơn trọn gói | `MEOWACC` Native Mac (`$39/mo` Small Studio cho 15 ghế) |
| **QA & Tự động hóa Desktop** | Tự động hóa luồng trình duyệt & macOS tin cậy mà không còn các kịch bản `8.5 s` hay gãy giữa chừng | Native Mac CUA (thị giác `13.45 ms`) hoặc `heav3ns-micro mcp` (`29` công cụ) |
| **Đội ngũ ưu tiên Bảo mật & Cô lập mạng** | Chạy mô hình cục bộ (Ollama/vLLM) trên mã nguồn nhạy cảm với tuyệt đối không kết nối mạng ra ngoài | `heav3ns-micro --local-only --provider ollama` |
| **Maintainer Mã nguồn mở** | Giữ cho các kho mã nguồn lớn luôn sạch sẽ, dễ đoán và thân thiện với người đóng góp lần đầu | `cargo test --lib`, `heav3ns-micro --flight` & `heav3ns-micro doctor` |
| **Nhà tích hợp Công cụ & Trình soạn thảo** | Nhúng một động cơ agent có tính tất định và sandbox vào bên trong IDE hiện có hoặc pipeline CI | `heav3ns-micro mcp` (JSON-RPC 2.0) hoặc `heav3ns-micro stdio` |

---

## Giấy phép

Phát hành theo **Giấy phép Apache, Phiên bản 2.0 (Apache License, Version 2.0)**. Xem toàn văn tại [`LICENSE`](../../LICENSE).
