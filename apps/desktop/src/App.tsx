import { useEffect, useState } from "react";
import ConsoleView from "./ConsoleView";
import OrbView from "./OrbView";

export default function App() {
  const [hash, setHash] = useState(window.location.hash);

  useEffect(() => {
    const onHash = () => setHash(window.location.hash);
    window.addEventListener("hashchange", onHash);
    return () => window.removeEventListener("hashchange", onHash);
  }, []);

  const isOrb = hash.startsWith("#/orb");

  useEffect(() => {
    document.body.className = isOrb ? "orb-mode" : "console-mode";
  }, [isOrb]);

  return isOrb ? <OrbView /> : <ConsoleView />;
}
