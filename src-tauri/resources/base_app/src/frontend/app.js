"use strict";

async function start() {
  const app = await window.microapps.ready;

  const name = app && typeof app.name === "string" ? app.name : "New App";
  const description =
    app && typeof app.description === "string" ? app.description : "";

  document.title = name;
  document.getElementById("app-name").textContent = name;
  document.getElementById("app-description").textContent = description;
}

void start();
