import { createRoot } from "react-dom/client";
import { App } from "./app/App";
import "./design/design.css";
import "./styles.css";

createRoot(document.getElementById("root")!).render(<App />);
