# MASTER PROMPT: XÂY DỰNG ỨNG DỤNG GIÁM SÁT LLM ĐA NỀN TẢNG KÈM DESKTOP PET (RUST + TAURI/EGUI)

## 1. TỔNG QUAN DỰ ÁN & TRIẾT LÝ THIẾT KẾ

Hãy đóng vai một **Principal Systems & Rust Engineer**. Nhiệm vụ của bạn là thiết kế và lập trình từng bước một ứng dụng giám sát lưu lượng gọi tới các LLM Provider (OpenAI, Anthropic, Google Gemini, Groq, OpenRouter, Ollama...) hoạt động ở tầng hệ điều hành (**Zero-Config**, không cần sửa code hay đổi `BASE_URL` của các AI Agent).

* **Tên dự án đề xuất:** `llm-pet-monitor` (hoặc `AetherPet`)
* **Triết lý "Giám sát minh bạch - Không lén lút" (Transparent Observability):**
  * Ứng dụng chạy dưới dạng dịch vụ nền (Background Daemon) để tự động bắt (intercept) lưu lượng mạng tới các LLM Provider.
  * Thay vì ẩn mình hoàn toàn, ứng dụng hiển thị một **Floating Desktop Pet** (linh vật 2D nổi lơ lửng, luôn nằm trên cùng - `always-on-top`, nền trong suốt, hỗ trợ click-through ở vùng rỗng) ngay trên màn hình làm việc.
  * **Tương tác trực quan theo thời gian thực:**
    * *Trạng thái nghỉ (Idle):* Pet ngủ gật, thở nhẹ hoặc nhìn quanh.
    * *Bắt được Request (Outbound):* Pet giật mình tỉnh dậy, mắt sáng lên, nhảy cẫng hoặc biến thành kính lúp soi dữ liệu.
    * *Đang nhận Stream (Streaming Tokens):* Pet gõ bàn phím liên tục hoặc "ăn" từng hạt ánh sáng tượng trưng cho các token đang chảy về theo tốc độ thực tế (TPS - Tokens Per Second).
    * *Hoàn thành / Cảnh báo chi phí:* Hiển thị bong bóng chat nhỏ (tooltip) báo số token & chi phí vừa tiêu tốn (vd: `+420 tokens | $0.002`), hoặc biểu cảm hốt hoảng/bốc khói nếu phát hiện Agent bị lặp vô hạn (infinite loop) hay vượt ngưỡng ngân sách.
    * *Tương tác người dùng:* Click vào Pet để mở nhanh Mini-Dashboard xem lịch sử prompt/response, thống kê chi phí theo từng Process/Container và nút tạm dừng (Pause) giám sát bất cứ lúc nào.

---

## 2. KIẾN TRÚC TỔNG THỂ (CROSS-PLATFORM WORKSPACE ARCHITECTURE)

Tổ chức dự án dưới dạng **Cargo Workspace** tách biệt rõ ràng giữa tầng thu thập dữ liệu đặc thù của từng hệ điều hành (Collector), tầng xử lý lõi dùng chung (Core Engine) và tầng giao diện Pet + Dashboard (UI).

```text
llm-pet-monitor/
├── Cargo.toml                  # Workspace definition
├── crates/
│   ├── monitor-common/         # Structs dùng chung (#[repr(C)] cho eBPF & Serde cho IPC)
│   ├── monitor-core/           # Lõi xử lý: HTTP/1.1 & HTTP/2 parser, SSE stream assembler,
│   │                           # Giải nén Gzip/Brotli, đếm token (tiktoken-rs), SQLite storage
│   ├── collector-linux-ebpf/   # [Linux] eBPF Uprobes (aya) gắn vào libssl.so & Go crypto/tls
│   ├── collector-mitm/         # [Windows & macOS] Transparent MITM Proxy (hudsucker + rcgen)
│   │                           # + Điều hướng gói tin (WinDivert trên Win / pf trên macOS)
│   ├── monitor-daemon/         # Background Service chạy quyền cao (root/Admin), quản lý Collector,
│   │                           # đẩy sự kiện real-time qua Local IPC (Unix Socket / Named Pipe)
│   └── pet-ui/                 # [Tauri v2 + React/Canvas hoặc egui] Giao diện Floating Pet
│                               # trong suốt + Bảng điều khiển thống kê chi tiết
```

---

## 3. YÊU CẦU KỸ THUẬT CHI TIẾT TỪNG MODULE

### A. `monitor-common` (Giao thức & Mô hình dữ liệu)
1. Định nghĩa `RawTlsChunk`:
   * `pid: u32`, `process_name: String`, `container_name: Option<String>`
   * `connection_id: u64` (kết hợp `pid` + `ssl_ptr` hoặc `source_port`)
   * `direction: Direction` (`OutboundRequest` | `InboundResponse`)
   * `timestamp_ns: u64`, `payload: Vec<u8>`
2. Định nghĩa `PetEvent` (gửi từ `monitor-daemon` sang `pet-ui` qua IPC / WebSocket nội bộ):
   * `ConnectionStarted { pid, process_name, provider, model }`
   * `TokenChunkReceived { connection_id, delta_tokens, current_tps }`
   * `RequestCompleted { connection_id, prompt_tokens, completion_tokens, cost_usd, ttft_ms, total_ms }`
   * `AlertTriggered { reason: AlertReason, message: String }` (vd: `HighCost`, `LoopDetected`, `RateLimit`)

### B. `collector-linux-ebpf` (Dành cho Linux / Ubuntu VPS / WSL2)
* **Công nghệ:** Thuần Rust với crate `aya` và `aya-ebpf`.
* **Cơ chế:**
  * Gắn `uprobe` vào `SSL_write` và `uprobe` + `uretprobe` vào `SSL_read` trên thư viện `libssl.so.3` / `libssl.so.1.1`.
  * Tự động quét `/proc/[pid]/maps` (kết hợp `notify` theo dõi tiến trình mới) để tự động attach uprobe vào các file `libssl.so` nằm trong Docker container overlayfs hoặc thư viện đóng gói riêng của Python (`cryptography`/`grpcio`).
  * Lấy `cgroup_id` qua `bpf_get_current_cgroup_id()` và ánh xạ qua `/proc/<pid>/cgroup` + Docker Socket để lấy tên Container.
  * Truyền dữ liệu về User Space qua `RingBuf` (kích thước 16MB, chunk tối đa 16KB).
  * **Ưu điểm:** Không cần cài Root CA Certificate, hoàn toàn không đụng chạm TLS hệ thống.

### C. `collector-mitm` (Dành cho Windows 11 & macOS)
* **Công nghệ:** `hudsucker`, `rcgen`, `rustls`, `tokio`.
* **Quản lý chứng chỉ an toàn (Security First):**
  * **Tuyệt đối không hardcode Root CA.** Ở lần khởi chạy đầu tiên trên máy người dùng, tự động sinh một cặp khóa Root CA độc nhất cho riêng máy đó (`Dsoft Local LLM Monitor CA`) bằng `rcgen`, lưu Private Key với quyền chỉ đọc của Admin.
  * Cung cấp lệnh CLI / nút bấm cài đặt tự động chứng chỉ vào **Windows Certificate Store (`ROOT`)** hoặc **macOS System Keychain**, đồng thời hỗ trợ thiết lập biến môi trường `SSL_CERT_FILE`, `REQUESTS_CA_BUNDLE`, `NODE_EXTRA_CA_CERTS` để tương thích với Python và Node.js.
* **Điều hướng lưu lượng chọn lọc (Selective Interception):**
  * Chỉ chặn và chuyển hướng lưu lượng cổng `443` đi tới danh sách domain/IP của các LLM Provider (`api.openai.com`, `api.anthropic.com`, `generativelanguage.googleapis.com`, `api.groq.com`, `openrouter.ai`...) vào cổng proxy cục bộ (`127.0.0.1:8443`). Toàn bộ lưu lượng web thông thường (ngân hàng, trình duyệt...) cho đi thẳng không chạm vào để tránh lỗi Certificate Pinning.
  * **Trên Windows:** Dùng `windivert` để redirect gói tin + `GetExtendedTcpTable` (crate `windows`) để tra ngược Source Port -> PID & tên file `.exe`.
  * **Trên macOS:** Dùng `pf` (`pfctl`) để redirect cổng cục bộ + `libproc` để tra ngược Source Port -> PID & tên ứng dụng.

### D. `monitor-core` (Lõi phân tích & Lưu trữ)
* **Ghép luồng & Giải mã:**
  * Gom các chunk byte theo `connection_id`. Hỗ trợ cả HTTP/1.1 và HTTP/2 frames (crate `h2`).
  * Tự động giải nén payload nếu header có `Content-Encoding: gzip` (`flate2`) hoặc `br` (`brotli`).
* **SSE Stream Parser & Token Counter:**
  * Phân tích các dòng `data: {...}` trong luồng Server-Sent Events (SSE) theo thời gian thực để bắn sự kiện `TokenChunkReceived` ngay lập tức cho Pet biểu diễn.
  * Tính toán **TTFT (Time To First Token)**, **TPS (Tokens Per Second)**, tổng độ trễ.
  * Dùng `tiktoken-rs` để đếm chính xác số token đầu vào/đầu ra (fallback khi provider không trả về trường `usage` trong stream), kết hợp bảng giá JSON cập nhật để tính chi phí USD.
* **Database:** Dùng `sqlx` (SQLite chế độ WAL mode) chạy trên background worker qua `tokio::sync::mpsc` để không bao giờ làm nghẽn luồng mạng.

### E. `pet-ui` (Floating Desktop Pet & Dashboard)
* **Công nghệ:** **Tauri v2** (nhẹ, dùng WebView có sẵn của OS, hỗ trợ tốt trên macOS, Windows và Linux X11/Wayland) kết hợp **HTML5 Canvas / Rive / Lottie** cho chuyển động mượt mà 60fps.
* **Cấu hình cửa sổ Pet:**
  * `transparent: true`, `decorations: false`, `alwaysOnTop: true`, `skipTaskbar: true`.
  * Hỗ trợ kéo thả (drag) Pet đặt ở bất kỳ góc nào trên màn hình; nhớ vị trí sau mỗi lần khởi động lại.
  * Hỗ trợ cơ chế **Click-through** ở vùng nền trong suốt xung quanh nhân vật để không cản trở thao tác chuột của người dùng vào các cửa sổ bên dưới.
* **Hệ thống State Machine cho Animation của Pet:**
  * `IDLE`: Thở nhẹ, chớp mắt, ngáp ngủ (sau 30s không có request).
  * `LISTENING / CATCHING`: Bật dậy, vểnh tai, hiển thị icon logo nhỏ của Provider đang được gọi (OpenAI / Claude / Gemini) và tên Process (vd: `python3`).
  * `EATING_TOKENS`: Nhai các hạt sáng bay vào miệng theo nhịp độ `current_tps`.
  * `CELEBRATE`: Vẫy tay / hiện bong bóng tóm tắt chi phí khi request hoàn tất.
  * `PANIC / OVERHEAT`: Đỏ mặt, bốc khói kèm âm thanh/rung nhẹ nếu phát hiện Agent gọi lặp liên tục > 10 lần/phút hoặc chi phí 1 phiên vượt ngưỡng cài đặt.
* **Popup Dashboard (Mở khi click đúp vào Pet):**
  * Hiển thị danh sách live các cuộc gọi LLM, xem chi tiết Prompt & Response (hỗ trợ render Markdown), biểu đồ chi phí theo ngày/theo từng Process (Agent), nút tạm dừng giám sát (Snooze/Pause) và nút gỡ bỏ Root CA sạch sẽ (Uninstall/Cleanup).

---

## 4. LỘ TRÌNH THỰC HIỆN TỪNG BƯỚC (HÃY THỰC HIỆN THEO THỨ TỰ NÀY)

Khi tôi yêu cầu bắt đầu code, hãy triển khai tuần tự qua 4 giai đoạn sau, kiểm thử chạy được từng phần trước khi sang phần tiếp theo:

1. **Giai đoạn 1 (Khung Workspace & Core Parser):** Tạo cấu trúc Cargo Workspace, viết `monitor-common` và bộ parser HTTP/SSE + đếm token trong `monitor-core` kèm unit test với dữ liệu mẫu của OpenAI & Anthropic.
2. **Giai đoạn 2 (Floating Pet UI MVP):** Dựng ứng dụng Tauri v2 với cửa sổ trong suốt, nhân vật Pet có đủ các trạng thái animation (`IDLE`, `CATCHING`, `EATING_TOKENS`, `PANIC`) và nhận sự kiện giả lập qua local WebSocket/IPC.
3. **Giai đoạn 3 (Collector cho Desktop - macOS & Windows):** Viết `collector-mitm` với `hudsucker` + `rcgen`, tự động tạo/cài đặt Local Root CA an toàn, tra cứu PID theo port và kết nối luồng sự kiện thật vào Pet UI.
4. **Giai đoạn 4 (Collector cho Linux Server - eBPF):** Viết `collector-linux-ebpf` bằng `aya` để bắt `SSL_write`/`SSL_read` không cần CA trên Ubuntu, đóng gói thành single binary daemon có thể gửi telemetry về Pet UI từ xa qua SSH tunnel hoặc chạy trực tiếp trên Linux Desktop.

---
**HƯỚNG DẪN BẮT ĐẦU:**
Hãy xác nhận bạn đã nắm rõ toàn bộ kiến trúc này, sau đó bắt đầu ngay với **Giai đoạn 1**: xuất ra cấu trúc file `Cargo.toml` của toàn bộ Workspace và code hoàn chỉnh cho crate `monitor-common`.