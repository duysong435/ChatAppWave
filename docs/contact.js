import { CONTACT } from "./config.js";

const place = document.getElementById("contact");
if (place && CONTACT) {
  const link = document.createElement("a");
  link.href = `mailto:${CONTACT}`;
  link.textContent = CONTACT;
  place.replaceChildren(place.dataset.before ?? "Mọi câu hỏi về dữ liệu của bạn: ", link);
}
