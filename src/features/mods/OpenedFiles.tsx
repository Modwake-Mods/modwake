import { listen } from "@tauri-apps/api/event";
import { useEffect } from "react";
import { useNavigate } from "react-router-dom";

import { ipc } from "@/lib/ipc";

import { addOpenedFiles } from "./openedQueue";

/**
 * Takes the files the system opened with Modwake to their game's page, which
 * installs them. Mount once.
 */
export function OpenedFiles() {
  const navigate = useNavigate();
  useEffect(() => {
    const take = async () => {
      const files = await ipc.takeOpenedFiles();
      const last = files[files.length - 1];
      if (!last) return;
      addOpenedFiles(files);
      navigate(`/game/${encodeURIComponent(last.gameId)}`);
    };
    const stop = listen("file-opened", () => void take());
    // Files that arrived while the window was loading.
    void stop.then(take);
    return () => void stop.then((unlisten) => unlisten());
  }, [navigate]);
  return null;
}
