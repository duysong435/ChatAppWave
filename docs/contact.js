import { CONTACT, OPERATOR } from "./config.js";

const operator = document.getElementById("operator");
if (operator && OPERATOR) operator.textContent = `Bên vận hành ứng dụng Wave và chịu trách nhiệm về dữ liệu của bạn: ${OPERATOR}.`;

const place = document.getElementById("contact");
if (place && CONTACT) {
  const link = document.createElement("a");
  link.href = `mailto:${CONTACT}`;
  link.textContent = CONTACT;
  place.replaceChildren(place.dataset.before ?? "Mọi câu hỏi về dữ liệu của bạn: ", link);
}
