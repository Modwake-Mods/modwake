import { ExistingFilesPrompt } from "@/features/mods/ExistingFilesPrompt";
import { CollectionLinks } from "@/features/mods/Collection";
import { OpenedFiles } from "@/features/mods/OpenedFiles";
import { ChooseFilePrompt } from "@/features/explore/ChooseFileDialog";
import { ModpackLinkPrompt } from "@/features/mods/ModpackDialog";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { BrowserRouter, Route, Routes } from "react-router-dom";

import { DeveloperPage } from "@/features/developer/DeveloperPage";
import { EditorPage } from "@/features/developer/EditorPage";
import { DownloadsPage } from "@/features/downloads/DownloadsPage";
import { QueuePage } from "@/features/downloads/QueuePage";
import { AddGamePage } from "@/features/games/AddGamePage";
import { GamePage } from "@/features/games/GamePage";
import { GamesPage } from "@/features/games/GamesPage";
import { Shell } from "@/features/layout/Shell";
import { SettingsPage, ThemeLoader } from "@/features/settings/SettingsPage";
import { UpdateBanner } from "@/features/update/UpdateBanner";
import { EventBridge } from "@/lib/events";
import { ConfirmProvider, ContextMenuProvider, ToastProvider, TooltipProvider } from "@/ui";

const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 30_000, refetchOnWindowFocus: false } },
});

export function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <TooltipProvider>
        <ToastProvider>
          <ConfirmProvider>
            <ContextMenuProvider>
              <ThemeLoader />
              <BrowserRouter>
                <EventBridge />
                <ModpackLinkPrompt />
                <ChooseFilePrompt />
                <OpenedFiles />
                <CollectionLinks />
                <ExistingFilesPrompt />
                <UpdateBanner />
                <Routes>
                  <Route element={<Shell />}>
                    <Route index element={<GamesPage />} />
                    <Route path="add-game" element={<AddGamePage />} />
                    <Route path="game/:id" element={<GamePage />} />
                    <Route path="settings/:tab?/:gameId?" element={<SettingsPage />} />
                    <Route path="downloads" element={<DownloadsPage />} />
                    <Route path="queue" element={<QueuePage />} />
                    <Route path="developer" element={<DeveloperPage />} />
                    <Route path="developer/:id/:section?" element={<EditorPage />} />
                  </Route>
                </Routes>
              </BrowserRouter>
            </ContextMenuProvider>
          </ConfirmProvider>
        </ToastProvider>
      </TooltipProvider>
    </QueryClientProvider>
  );
}
