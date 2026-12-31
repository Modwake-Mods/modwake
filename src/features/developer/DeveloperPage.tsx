import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
  AlertCircle,
  CheckCircle2,
  FileArchive,
  FlaskConical,
  FolderOpen,
  Gamepad2,
  MoreHorizontal,
  Pencil,
  Plus,
  Trash2,
} from "lucide-react";
import { useState } from "react";
import { Link, useNavigate } from "react-router-dom";

import { useGames } from "@/features/games/hooks";
import { errorMessage } from "@/features/mods/notify";
import { ipc, type DevProject } from "@/lib/ipc";
import { mediaUrl } from "@/lib/media";
import {
  Button,
  Dialog,
  EmptyState,
  Menu,
  MenuItem,
  MenuLabel,
  MenuSeparator,
  Select,
  Spinner,
  TextInput,
  Tooltip,
  useToast,
} from "@/ui";

import {
  developerPath,
  devProjectsKey,
  useDeletePlugin,
  useDevProjects,
  useExportPlugin,
} from "./hooks";
import { GAME_ID_PATTERN, slugify } from "./model";

/** Developer mode: the game plugins made in Modwake. */
export function DeveloperPage() {
  const { data: projects, isPending } = useDevProjects();
  const [creating, setCreating] = useState(false);

  return (
    <section className="animate-fade-in p-7">
      <div className="flex items-center justify-between gap-4">
        <h1 className="mw-section-title">Developer</h1>
        <Button onClick={() => setCreating(true)}>
          <Plus className="size-4" />
          New plugin
        </Button>
      </div>
      <p className="mt-3 max-w-2xl text-sm text-muted">
        Make the plugin of a game without writing TOML by hand. Plugins made here appear in the
        library like any other game, marked{" "}
        <span className="font-medium text-warning">Unofficial</span>, and can be exported as a zip
        to share.
      </p>

      <div className="mt-7">
        {isPending ? (
          <Spinner />
        ) : !projects || projects.length === 0 ? (
          <EmptyState
            title="No plugins yet"
            hint="Start from scratch, or copy the plugin of a game you already have and change it."
            action={
              <Button onClick={() => setCreating(true)}>
                <Plus className="size-4" />
                New plugin
              </Button>
            }
          />
        ) : (
          <div className="grid gap-3 lg:grid-cols-2">
            {projects.map((project) => (
              <ProjectCard key={project.id} project={project} />
            ))}
          </div>
        )}
      </div>

      <CreateDialog open={creating} onClose={() => setCreating(false)} />
    </section>
  );
}

function ProjectCard({ project }: { project: DevProject }) {
  const navigate = useNavigate();
  const exportPlugin = useExportPlugin();
  const remove = useDeletePlugin();
  return (
    <div className="mw-panel group flex items-center gap-4 rounded-2xl p-4 transition-colors hover:border-accent/40">
      <Link to={developerPath(project.id)} className="flex min-w-0 grow items-center gap-4">
        <span className="flex size-12 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-black/30">
          {project.icon ? (
            <img src={mediaUrl(project.icon)} alt="" className="size-10 object-contain" />
          ) : (
            <Gamepad2 className="size-6 text-muted" />
          )}
        </span>
        <span className="min-w-0 grow">
          <span className="flex items-center gap-2">
            <span className="truncate text-sm font-semibold">{project.name}</span>
            {project.version && <span className="text-xs text-muted">v{project.version}</span>}
          </span>
          <span className="block truncate font-mono text-xs text-muted">{project.id}</span>
          {project.error ? (
            <Tooltip label={project.error}>
              <span className="mt-1 flex items-center gap-1.5 text-xs text-danger">
                <AlertCircle className="size-3.5 shrink-0" />
                <span className="truncate">Not in the library: {project.error}</span>
              </span>
            </Tooltip>
          ) : (
            <span className="mt-1 flex items-center gap-1.5 text-xs text-success">
              <CheckCircle2 className="size-3.5" />
              In the library
            </span>
          )}
        </span>
      </Link>
      <Button
        variant="secondary"
        className="px-3 py-1.5 text-xs"
        onClick={() => navigate(developerPath(project.id))}
      >
        <Pencil className="size-3.5" />
        Edit
      </Button>
      <Menu
        trigger={
          <button
            aria-label="More"
            className="flex size-8 items-center justify-center rounded-ui text-muted transition-colors hover:bg-white/10 hover:text-fg"
          >
            <MoreHorizontal className="size-4" />
          </button>
        }
      >
        <MenuItem
          icon={<Gamepad2 className="size-4" />}
          disabled={!project.loaded}
          onSelect={() => navigate(`/game/${project.id}`)}
        >
          Open in library
        </MenuItem>
        <MenuItem
          icon={<FileArchive className="size-4" />}
          onSelect={() => exportPlugin.mutate(project.id)}
        >
          Export as .zip
        </MenuItem>
        <MenuItem
          icon={<FolderOpen className="size-4" />}
          onSelect={() => void ipc.devOpenFolder(project.id)}
        >
          Open plugin folder
        </MenuItem>
        <MenuSeparator />
        <MenuItem
          icon={<Trash2 className="size-4" />}
          danger
          onSelect={() => remove.mutate({ id: project.id, name: project.name })}
        >
          Delete plugin
        </MenuItem>
      </Menu>
    </div>
  );
}

function CreateDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  return (
    <Dialog open={open} title="New game plugin" onClose={onClose} size="md">
      {open && <CreateForm onClose={onClose} />}
    </Dialog>
  );
}

function CreateForm({ onClose }: { onClose: () => void }) {
  const { data: games = [] } = useGames();
  const { data: projects = [] } = useDevProjects();
  const [name, setName] = useState("");
  const [id, setId] = useState("");
  const [idEdited, setIdEdited] = useState(false);
  const [template, setTemplate] = useState<string | null>(null);
  const navigate = useNavigate();
  const toast = useToast();
  const client = useQueryClient();

  const finalId = idEdited ? id : slugify(name);
  const taken = games.some((g) => g.id === finalId) || projects.some((p) => p.id === finalId);
  const idError = !finalId
    ? null
    : !GAME_ID_PATTERN.test(finalId)
      ? "Use lowercase letters, digits, - and _."
      : taken
        ? "A game with this id already exists."
        : null;
  const templateGame = games.find((g) => g.id === template);

  const create = useMutation({
    mutationFn: () => ipc.devCreate(finalId, name.trim(), template),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: devProjectsKey });
      void client.invalidateQueries({ queryKey: ["games"] });
      onClose();
      navigate(developerPath(finalId));
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  return (
    <form
      className="space-y-5"
      onSubmit={(event) => {
        event.preventDefault();
        if (name.trim() && finalId && !idError) create.mutate();
      }}
    >
      <div className="flex items-start gap-3 rounded-lg border border-warning/30 bg-warning/10 px-3.5 py-3 text-xs">
        <FlaskConical className="mt-0.5 size-4 shrink-0 text-warning" />
        <span>
          The game is added to your library right away and shown as Unofficial. Changes are saved as
          you edit.
        </span>
      </div>
      <label className="block text-xs font-medium">
        Game name
        <TextInput
          autoFocus
          className="mt-1.5"
          value={name}
          placeholder="My Game"
          maxLength={80}
          onChange={(event) => setName(event.target.value)}
        />
      </label>
      <label className="block text-xs font-medium">
        Game id
        <TextInput
          className="mt-1.5 font-mono text-[13px]"
          value={finalId}
          placeholder="mygame"
          maxLength={64}
          onChange={(event) => {
            setIdEdited(true);
            setId(event.target.value);
          }}
        />
        <span
          className={
            idError
              ? "mt-1 block text-[11px] text-danger"
              : "mt-1 block text-[11px] font-normal text-muted"
          }
        >
          {idError ?? "Mods and settings are stored under this id. It cannot change later."}
        </span>
      </label>
      <div className="text-xs font-medium">
        Start from
        <Select
          className="mt-1.5 w-full"
          value={templateGame ? `A copy of ${templateGame.name}` : "A blank plugin"}
        >
          <MenuItem active={template === null} onSelect={() => setTemplate(null)}>
            A blank plugin
          </MenuItem>
          {games.length > 0 && (
            <>
              <MenuSeparator />
              <MenuLabel>Copy the plugin of</MenuLabel>
              {games.map((game) => (
                <MenuItem
                  key={game.id}
                  active={template === game.id}
                  onSelect={() => setTemplate(game.id)}
                >
                  {game.name}
                </MenuItem>
              ))}
            </>
          )}
        </Select>
        <span className="mt-1 block text-[11px] font-normal text-muted">
          A copy keeps every setting, picture and script of that plugin.
        </span>
      </div>
      <div className="flex justify-end gap-2 pt-1">
        <Button variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" disabled={!name.trim() || !finalId || !!idError || create.isPending}>
          Create plugin
        </Button>
      </div>
    </form>
  );
}
