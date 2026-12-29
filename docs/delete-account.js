// Deletes an account as the app does (src/pages/security.rs): first the files,
// which the database cannot delete, then the account.

function told(message) {
  return Object.assign(new Error(message), { told: message });
}

/** What the server knows the account by, or nothing if `text` is neither: as src/phone.rs has it. */
export function readLogin(text) {
  text = text.trim();
  if (text.includes("@")) return { email: text };
  if (/[^0-9 +\-.()/\u00a0]/.test(text)) return undefined;
  const digits = text.replace(/[^0-9]/g, "");
  let number;
  if (text.startsWith("+")) number = digits;
  else if (digits.startsWith("00")) number = digits.slice(2);
  else if (/^0\d{9,10}$/.test(digits)) number = "84" + digits.slice(1);
  else if (/^84\d{9}$/.test(digits)) number = digits;
  return /^[1-9]\d{7,14}$/.test(number ?? "") ? { phone: "+" + number } : undefined;
}

/** `ask` is `fetch`, but in a test. */
export async function deleteAccount(server, key, text, password, ask = fetch) {
  const send = async (method, path, body, token) => {
    const response = await ask(server + path, {
      method,
      headers: { apikey: key, "Content-Type": "application/json", ...(token && { Authorization: `Bearer ${token}` }) },
      body: JSON.stringify(body),
    });
    const text = await response.text();
    const answer = text ? JSON.parse(text) : null;
    if (response.ok) return answer;
    if (response.status === 429) throw told("Thao tác quá nhanh. Đợi một lát rồi thử lại.");
    if (answer?.error_code === "invalid_credentials") throw told("Email, số điện thoại hoặc mật khẩu không đúng.");
    if (answer?.error_code === "email_not_confirmed") throw told("Email chưa được xác nhận. Kiểm tra hộp thư.");
    if (answer?.error_code === "phone_not_confirmed") throw told("Số điện thoại chưa được xác nhận. Đăng nhập trong ứng dụng để nhận mã.");
    throw new Error(`${path}: ${response.status}`);
  };

  const login = readLogin(text);
  if (!login) throw told("Nhập email hoặc số điện thoại hợp lệ.");
  const { access_token: token } = await send("POST", "/auth/v1/token?grant_type=password", { ...login, password });
  // As many times as there are pages; one that stays must not be a loop without end.
  for (let page = 0; ; page++) {
    const files = await send("POST", "/rest/v1/rpc/my_files", {}, token);
    if (files.length === 0) break;
    if (page === 200) throw new Error("files stay");
    for (const bucket of new Set(files.map((file) => file.bucket))) {
      const prefixes = files.filter((file) => file.bucket === bucket).map((file) => file.path);
      await send("DELETE", `/storage/v1/object/${bucket}`, { prefixes }, token);
    }
  }
  await send("POST", "/rest/v1/rpc/delete_account", {}, token);
}
