import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import { initCore } from "./core";
import "./styles.css";

const root = ReactDOM.createRoot(document.getElementById("root")!);

initCore()
  .then(() => {
    root.render(
      <React.StrictMode>
        <App />
      </React.StrictMode>,
    );
  })
  .catch((err) => {
    root.render(<pre className="fatal">Could not start the HYUUMANOIDO core: {String(err)}</pre>);
  });
