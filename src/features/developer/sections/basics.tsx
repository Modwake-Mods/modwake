import { open } from "@tauri-apps/plugin-dialog";
import { useMutation } from "@tanstack/react-query";
import {
  Download,
  Fingerprint,
  ImageOff,
  ImagePlus,
  Images,
  Loader2,
  Play,
  Radar,
  Search,
  Trash2,
} from "lucide-react";
import { useState } from "react";

import type { LogoPin } from "@/bindings";
import { logoBox } from "@/features/games/Hero";
import { UnofficialBadge } from "@/features/games/UnofficialBadge";
import { errorMessage } from "@/features/mods/notify";
import { cn } from "@/lib/cn";
import { ipc, type SteamApp } from "@/lib/ipc";
import { mediaUrl } from "@/lib/media";
import { Button, Checkbox, MenuItem, Select, TextInput, useToast } from "@/ui";

import {
  Check,
  CheckRow,
  Chips,
  Field,
  Grid,
  Group,
  ListEditor,
  nextId,
  Optional,
  Percent,
  Platforms,
  Section,
  Text,
  useEditor,
  useValue,
} from "../fields";
import {
  IMAGE_SLOTS,
  isObject,
  LOGO_PINS,
  objList,
  PLACEHOLDERS,
  str,
  strList,
  type ImageSlot,
  type Json,
} from "../model";

const CATEGORIES = [
  "Action",
  "Adventure",
  "RPG",
  "Simulation",
  "Strategy",
  "Sandbox",
  "Survival",
  "Shooter",
  "Racing",
  "Sports",
  "Puzzle",
  "Horror",
];

export function GeneralSection() {
  const { projectId, draft } = useEditor();
  const game = isObject(draft.game) ? draft.game : {};
  return (
    <Section
      id="general"
      title="General"
      icon={<Fingerprint />}
      description="Name, version and who made the plugin."
      summary={str(game.version) ? `v${str(game.version)}` : undefined}
    >
      <Group title="Identity">
        <Grid>
          <Field
            label="Game id"
            hint="Set when the plugin was created. Mods and settings are stored under it."
          >
            <div className="rounded-ui border border-line bg-black/10 px-3 py-1.5 font-mono text-[13px] text-muted">
              {projectId}
            </div>
          </Field>
          <Text path={["game", "name"]} label="Name" required placeholder="My Game" />
          <Text
            path={["game", "short_name"]}
            label="Short name"
            hint="Used where the full name does not fit."
          />
          <Text
            path={["game", "version"]}
            label="Plugin version"
            placeholder="0.1.0"
            hint="Version of this plugin, not of the game."
          />
        </Grid>
      </Group>
      <Group title="Credits">
        <Grid cols={3}>
          <Text path={["game", "author"]} label="Plugin author" placeholder="Your name" />
          <Text path={["game", "publisher"]} label="Game publisher" />
          <Text path={["game", "category"]} label="Category" suggestions={CATEGORIES} />
        </Grid>
      </Group>
      <Group title="Operating systems" hint="The plugin is not offered on the systems left out.">
        <Platforms path={["game", "platforms"]} label="Supported platforms" />
      </Group>
    </Section>
  );
}

// ---------------------------------------------------------------------------
// Artwork.

interface LogoValue {
  pin: LogoPin;
  width: number | null;
  height: number | null;
  boxed: boolean;
}

function readLogo(value: Json | undefined): LogoValue {
  if (typeof value === "string")
    return { pin: value as LogoPin, width: null, height: null, boxed: false };
  if (isObject(value)) {
    return {
      pin: (str(value.pinned_position) || "BottomLeft") as LogoPin,
      width: typeof value.width_pct === "number" ? value.width_pct : null,
      height: typeof value.height_pct === "number" ? value.height_pct : null,
      boxed: true,
    };
  }
  return { pin: "BottomLeft", width: null, height: null, boxed: false };
}

function writeLogo(logo: LogoValue): Json | undefined {
  if (!logo.boxed) return logo.pin === "BottomLeft" ? undefined : logo.pin;
  const box: Record<string, Json> = { pinned_position: logo.pin };
  if (logo.width !== null) box.width_pct = logo.width;
  if (logo.height !== null) box.height_pct = logo.height;
  return box;
}

function useMediaSrc(slot: ImageSlot) {
  const { draft, dir, stamp } = useEditor();
  const rel = isObject(draft.media) ? str(draft.media[slot]) : "";
  return rel ? `${mediaUrl(`${dir}/${rel}`)}?v=${stamp}` : undefined;
}

export function ArtworkSection() {
  const { draft } = useEditor();
  const media = isObject(draft.media) ? draft.media : {};
  const count = IMAGE_SLOTS.filter(({ slot }) => str(media[slot])).length;
  return (
    <Section
      id="artwork"
      title="Artwork"
      icon={<Images />}
      description="Cover, banner, logo and icon shown across Modwake."
      summary={`${count} of ${IMAGE_SLOTS.length}`}
      tone={count === 0 ? "warning" : "default"}
    >
      <SteamImport />
      <Group title="Pictures" hint="Pictures are copied into the media folder of the plugin.">
        <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
          {IMAGE_SLOTS.map((slot) => (
            <ImageSlotCard key={slot.slot} {...slot} />
          ))}
        </div>
      </Group>
      <LogoPosition />
      <Group title="Preview" hint="How the game looks on its page and in the library.">
        <Preview />
      </Group>
    </Section>
  );
}

const STEAM_SLOTS = ["library", "banner", "logo", "header"] as const;

/**
 * Fills the artwork and the game details from the Steam store, found by
 * name, store address or app id. SteamDB has no public API; Steam's own
 * store does.
 */
function SteamImport() {
  const { projectId, draft, update, bump } = useEditor();
  const toast = useToast();
  const stores = isObject(draft.stores) ? draft.stores : {};
  const game = isObject(draft.game) ? draft.game : {};
  const [query, setQuery] = useState(str(stores.steam) || str(game.name));
  const [picked, setPicked] = useState<SteamApp | null>(null);
  const [slots, setSlots] = useState<string[]>([...STEAM_SLOTS]);
  const [details, setDetails] = useState(true);

  const search = useMutation({
    mutationFn: () => ipc.steamSearch(query),
    onSuccess: (found) => {
      setPicked(found.length === 1 ? (found[0] ?? null) : null);
      if (found.length === 0) toast.push("info", "Steam has no game by that name.");
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const importApp = useMutation({
    mutationFn: (app: SteamApp) => ipc.steamImport(projectId, app.appId, slots),
    onSuccess: (result) => {
      for (const [slot, image] of Object.entries(result.images)) update(["media", slot], image.path);
      update(["stores", "steam"], String(result.appId));
      if (details) {
        if (!str(game.name)) update(["game", "name"], result.name);
        const company = result.publishers[0] ?? result.developers[0];
        if (company) update(["game", "publisher"], company);
        const genre = result.genres.find((name) => CATEGORIES.includes(name)) ?? result.genres[0];
        if (genre) update(["game", "category"], genre);
      }
      bump();
      const count = Object.keys(result.images).length;
      toast.push(
        "success",
        `Imported ${count} ${count === 1 ? "picture" : "pictures"} from ${result.name}.${
          slots.length > count ? " Steam had no file for the rest." : ""
        }${details && result.developers.length > 0 ? ` Developer: ${result.developers.join(", ")}.` : ""}`,
      );
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  const results = search.data ?? [];
  return (
    <Group
      title="Import from Steam"
      hint="Search by name, store address or app id. The cover, banner, logo and header come from Steam; the icon is not offered there."
    >
      <div className="rounded-xl border border-line bg-white/[0.02] p-4">
        <form
          className="flex items-center gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            if (query.trim()) search.mutate();
          }}
        >
          <TextInput
            className="min-w-0 grow"
            placeholder="Game name, store link or app id"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
          <Button type="submit" variant="secondary" disabled={!query.trim() || search.isPending}>
            {search.isPending ? <Loader2 className="size-4 animate-spin" /> : <Search className="size-4" />}
            Search
          </Button>
        </form>

        {results.length > 1 && (
          <ul className="mt-3 grid max-h-64 gap-1.5 overflow-y-auto sm:grid-cols-2">
            {results.map((app) => (
              <li key={app.appId}>
                <button
                  onClick={() => setPicked(app)}
                  className={cn(
                    "flex w-full min-w-0 items-center gap-3 rounded-ui border px-2 py-1.5 text-left transition-colors",
                    picked?.appId === app.appId
                      ? "border-accent/60 bg-accent/15"
                      : "border-transparent bg-black/20 hover:bg-black/30",
                  )}
                >
                  {app.image ? (
                    <img src={app.image} alt="" className="h-9 w-[4.5rem] shrink-0 rounded object-cover" />
                  ) : (
                    <span className="h-9 w-[4.5rem] shrink-0 rounded bg-black/30" />
                  )}
                  <span className="min-w-0">
                    <span className="block truncate text-sm">{app.name}</span>
                    <span className="block font-mono text-[11px] text-muted">{app.appId}</span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}

        {picked && (
          <div className="mt-4 flex flex-wrap items-center gap-x-5 gap-y-3 border-t border-line pt-4">
            <div className="flex min-w-0 items-center gap-3">
              {picked.image && <img src={picked.image} alt="" className="h-10 w-20 shrink-0 rounded object-cover" />}
              <div className="min-w-0">
                <p className="truncate text-sm font-medium">{picked.name}</p>
                <p className="font-mono text-[11px] text-muted">app {picked.appId}</p>
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-3">
              {STEAM_SLOTS.map((slot) => (
                <Checkbox
                  key={slot}
                  checked={slots.includes(slot)}
                  onChange={(on) => setSlots(on ? [...slots, slot] : slots.filter((entry) => entry !== slot))}
                  label={IMAGE_SLOTS.find((entry) => entry.slot === slot)?.label ?? slot}
                />
              ))}
              <Checkbox checked={details} onChange={setDetails} label="Publisher and category" />
            </div>
            <Button
              className="ml-auto"
              disabled={importApp.isPending || (slots.length === 0 && !details)}
              onClick={() => importApp.mutate(picked)}
            >
              {importApp.isPending ? <Loader2 className="size-4 animate-spin" /> : <Download className="size-4" />}
              Import
            </Button>
          </div>
        )}
      </div>
    </Group>
  );
}

function ImageSlotCard({ slot, label, size, hint, aspect }: (typeof IMAGE_SLOTS)[number]) {
  const { projectId, bump } = useEditor();
  const [value, setValue] = useValue(["media", slot]);
  const rel = str(value);
  const src = useMediaSrc(slot);
  const [broken, setBroken] = useState(false);
  const toast = useToast();

  const choose = useMutation({
    mutationFn: async () => {
      const picked = await open({
        multiple: false,
        filters: [
          { name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif", "svg", "ico"] },
        ],
      });
      if (typeof picked !== "string") return null;
      return ipc.devSetImage(projectId, slot, picked);
    },
    onSuccess: (image) => {
      if (!image) return;
      setValue(image.path);
      setBroken(false);
      bump();
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });
  const remove = useMutation({
    mutationFn: async () => {
      if (rel.startsWith("media/")) await ipc.devRemoveFile(projectId, rel);
    },
    onSuccess: () => {
      setValue(undefined);
      bump();
    },
    onError: (error) => toast.push("error", errorMessage(error)),
  });

  return (
    <div className="flex flex-col overflow-hidden rounded-xl border border-line bg-white/[0.02]">
      <div className="flex items-center justify-center bg-[repeating-conic-gradient(rgb(255_255_255/0.04)_0_25%,transparent_0_50%)] bg-[length:16px_16px] p-3">
        <div
          className={cn(
            "relative max-h-44 w-full overflow-hidden rounded-md",
            aspect,
            slot === "library" && "w-auto h-44",
          )}
        >
          {src && !broken ? (
            <img
              src={src}
              alt={label}
              onError={() => setBroken(true)}
              className={cn(
                "size-full",
                slot === "logo" || slot === "icon" ? "object-contain" : "object-cover",
              )}
            />
          ) : (
            <div className="flex size-full flex-col items-center justify-center gap-1 rounded-md border border-dashed border-white/15 text-muted">
              <ImageOff className="size-5" />
              <span className="text-[11px]">{rel && broken ? "File not found" : "No picture"}</span>
            </div>
          )}
        </div>
      </div>
      <div className="flex grow flex-col gap-2 border-t border-line px-3 py-3">
        <div>
          <div className="flex items-baseline justify-between gap-2">
            <span className="text-sm font-medium">{label}</span>
            <span className="text-[11px] text-muted">{size}</span>
          </div>
          <p className="text-[11px] text-muted">{hint}</p>
          {rel && <p className="mt-1 truncate font-mono text-[11px] text-fg/60">{rel}</p>}
        </div>
        <div className="mt-auto flex gap-2">
          <Button
            variant="secondary"
            className="grow px-3 py-1.5 text-xs"
            disabled={choose.isPending}
            onClick={() => choose.mutate()}
          >
            {choose.isPending ? (
              <Loader2 className="size-3.5 animate-spin" />
            ) : (
              <ImagePlus className="size-3.5" />
            )}
            {rel ? "Replace" : "Choose picture"}
          </Button>
          {rel && (
            <Button
              variant="ghost"
              className="text-xs"
              disabled={remove.isPending}
              onClick={() => remove.mutate()}
            >
              <Trash2 className="size-3.5" />
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}

function LogoPosition() {
  const [value, setValue] = useValue(["media", "logo_position"]);
  const logo = readLogo(value);
  const set = (patch: Partial<LogoValue>) => setValue(writeLogo({ ...logo, ...patch }));
  const pinLabel = LOGO_PINS.find((pin) => pin.value === logo.pin)?.label ?? logo.pin;
  return (
    <Group
      title="Logo placement"
      hint="Where the logo sits on the banner. Steam publishes these values as library_assets.logo_position."
    >
      <Grid>
        <Field label="Position">
          <Select value={pinLabel} className="w-full">
            {LOGO_PINS.map((pin) => (
              <MenuItem
                key={pin.value}
                active={pin.value === logo.pin}
                onSelect={() => set({ pin: pin.value as LogoPin })}
              >
                {pin.label}
              </MenuItem>
            ))}
          </Select>
        </Field>
        <Field label="Size">
          <CheckRow
            checked={logo.boxed}
            label="Fit the logo into a box"
            hint="A box of a percentage of the banner, as Steam does."
            onChange={(boxed) =>
              set({
                boxed,
                width: boxed ? (logo.width ?? 40) : null,
                height: boxed ? (logo.height ?? 50) : null,
              })
            }
          />
        </Field>
        {logo.boxed && (
          <>
            <Percent
              label="Box width"
              value={logo.width ?? 55}
              onChange={(width) => set({ width })}
            />
            <Percent
              label="Box height"
              value={logo.height ?? 100}
              onChange={(height) => set({ height })}
            />
          </>
        )}
      </Grid>
    </Group>
  );
}

/** The game as the library and its page will show it. */
export function Preview() {
  const { draft } = useEditor();
  const name = isObject(draft.game) ? str(draft.game.name) : "";
  const media = isObject(draft.media) ? draft.media : {};
  const logo = readLogo(media.logo_position);
  const box = logoBox({ pinnedPosition: logo.pin, widthPct: logo.width, heightPct: logo.height });
  const banner = useMediaSrc("banner");
  const logoSrc = useMediaSrc("logo");
  const library = useMediaSrc("library");

  return (
    <div className="flex flex-col gap-4 lg:flex-row lg:items-start">
      <div className="relative aspect-[1920/620] grow overflow-hidden rounded-lg bg-black/40 ring-1 ring-white/10">
        {banner && (
          <img src={banner} alt="" className="absolute inset-0 size-full object-cover object-top" />
        )}
        <div className="absolute inset-0 bg-gradient-to-t from-black/70 via-black/10 to-black/30" />
        <UnofficialBadge size="md" className="absolute right-3 top-3 z-10" />
        <div className="absolute inset-x-[3%] inset-y-[8%]">
          {logoSrc ? (
            box.style ? (
              <div className={cn("absolute", box.pin.box)} style={box.style}>
                <img src={logoSrc} alt="" className={cn("size-full object-contain", box.pin.fit)} />
              </div>
            ) : (
              <img
                src={logoSrc}
                alt=""
                className={cn("absolute max-h-full max-w-[55%]", box.pin.box)}
              />
            )
          ) : (
            <span className={cn("absolute text-xl font-semibold drop-shadow", box.pin.box)}>
              {name || "Game name"}
            </span>
          )}
        </div>
      </div>
      <div className="relative aspect-[2/3] w-36 shrink-0 overflow-hidden rounded-lg bg-black/30 ring-1 ring-white/10">
        {library ? (
          <img src={library} alt="" className="size-full object-cover" />
        ) : (
          <div className="flex size-full items-center justify-center p-3 text-center text-xs font-medium">
            {name || "Game name"}
          </div>
        )}
        <UnofficialBadge size="sm" className="absolute right-1.5 top-1.5" />
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Finding the game.

export function DetectionSection() {
  const { draft } = useEditor();
  const stores = isObject(draft.stores) ? draft.stores : {};
  const launch = isObject(draft.launch) ? draft.launch : {};
  const storeCount = ["steam", "epic", "gog", "ubisoft"].filter((key) => str(stores[key])).length;
  const required = strList(launch.required_files).length;
  const paths = objList(draft.paths);
  const pathIds = paths.map((p) => `{${str(p.id)}}`).filter((p) => p !== "{}");
  return (
    <Section
      id="detection"
      title="Finding the game"
      icon={<Radar />}
      description="Store ids and files that tell Modwake where the game is installed."
      summary={
        storeCount + required === 0 ? "Manual only" : `${storeCount} stores · ${required} files`
      }
      tone={storeCount + required === 0 ? "warning" : "default"}
    >
      <Group
        title="Stores"
        hint="Only the stores the user has are searched. Leave a store empty when the game is not sold there."
      >
        <Grid>
          <Text path={["stores", "steam"]} label="Steam app id" placeholder="377160" mono />
          <Text
            path={["stores", "epic"]}
            label="Epic Games AppName"
            placeholder="As in the launcher manifests"
            mono
          />
          <Text path={["stores", "gog"]} label="GOG product id" mono />
          <Text
            path={["stores", "ubisoft"]}
            label="Ubisoft Connect id"
            hint="The id under Ubisoft\Launcher\Installs."
            mono
          />
          <Text
            path={["stores", "nexus"]}
            label="Nexus Mods domain"
            placeholder="fallout4"
            hint="Adds Nexus Mods to the Explore tab and lets its nxm:// links install here."
            mono
          />
          <Text
            path={["stores", "curseforge"]}
            label="CurseForge game"
            placeholder="sims4"
            hint="The game's name in curseforge.com addresses, or its numeric id."
            mono
          />
        </Grid>
      </Group>
      <Group title="Game folder">
        <Grid cols={1}>
          <Chips
            path={["launch", "required_files"]}
            label="Required files"
            hint="Every file must exist for a folder to count as the game. Relative to the game folder."
            placeholder="Game.exe, Data/Game.esm"
          />
          <Chips
            path={["stores", "paths"]}
            label="Other folders to check"
            hint="Checked in order when no store finds the game."
            placeholder="{appdata}/.minecraft"
            suggestions={PLACEHOLDERS}
          />
        </Grid>
      </Group>
      <Group
        title="Named folders"
        hint="Folders only known at run time, such as a documents folder translated with the game language. The first candidate that exists wins; the last part may contain *. The id then works as a placeholder."
      >
        <ListEditor
          path={["paths"]}
          addLabel="Add named folder"
          empty="No named folders."
          create={(items) => ({ id: nextId(items, "user"), candidates: [] })}
          title={(item) => (
            <span className="font-mono text-[13px]">
              {`{${str(item.id) || "id"}}`}{" "}
              <span className="text-muted">{strList(item.candidates)[0] ?? ""}</span>
            </span>
          )}
        >
          {(path) => (
            <>
              <Text
                path={[...path, "id"]}
                label="Id"
                required
                mono
                hint="Letters, digits, - and _. Not a built-in placeholder name."
              />
              <Chips
                path={[...path, "candidates"]}
                label="Candidates"
                placeholder="{documents}/Electronic Arts/The Sims 4"
                suggestions={[...PLACEHOLDERS, ...pathIds]}
              />
            </>
          )}
        </ListEditor>
      </Group>
    </Section>
  );
}

// ---------------------------------------------------------------------------
// Launching.

export function LaunchSection() {
  const { draft } = useEditor();
  const launch = isObject(draft.launch) ? draft.launch : {};
  const executable = str(launch.executable);
  return (
    <Section
      id="launch"
      title="Launching"
      icon={<Play />}
      description="The program Play starts, its arguments and other launchers."
      summary={executable || "No executable"}
      tone={executable ? "default" : "warning"}
    >
      <Group title="Main executable">
        <Grid>
          <Text
            path={["launch", "executable"]}
            label="Executable"
            required
            placeholder="Game.exe"
            mono
            hint="Relative to the game folder, or a placeholder path outside it."
            suggestions={PLACEHOLDERS}
          />
          <Chips
            path={["launch", "args"]}
            label="Arguments"
            placeholder="-windowed"
            hint="The user can add more in Manage game."
          />
          <div className="md:col-span-full">
            <Check
              path={["launch", "via_steam"]}
              label="Offer Steam as a launcher"
              hint="Even when the game was found in another store."
            />
          </div>
        </Grid>
      </Group>
      <Group
        title="Other launchers"
        hint="Script extenders and other programs that start the game."
      >
        <ListEditor
          path={["launch", "alternatives"]}
          addLabel="Add launcher"
          empty="Play always uses the main executable or the store."
          create={(items) => ({ id: nextId(items, "loader"), executable: "" })}
          title={(item) => (
            <span>
              {str(item.name) || str(item.id) || "Launcher"}{" "}
              <span className="font-mono text-xs text-muted">{str(item.executable)}</span>
              {item.prefer_if_exists === true && (
                <span className="ml-2 text-[11px] text-accent-soft">preferred</span>
              )}
            </span>
          )}
        >
          {(path) => (
            <>
              <Grid>
                <Text path={[...path, "id"]} label="Id" required mono />
                <Text path={[...path, "name"]} label="Name" placeholder="F4SE" />
                <Text
                  path={[...path, "executable"]}
                  label="Executable"
                  required
                  mono
                  placeholder="f4se_loader.exe"
                />
                <Chips path={[...path, "args"]} label="Arguments" />
              </Grid>
              <Check
                path={[...path, "prefer_if_exists"]}
                label="Use by default when it is installed"
                hint="Becomes the launcher of Play whenever its executable exists."
              />
              <Platforms path={[...path, "platforms"]} />
            </>
          )}
        </ListEditor>
      </Group>
      <Group
        title="Per platform"
        hint="Replace the executable, required files or arguments on one operating system."
      >
        <div className="space-y-2">
          {(["linux", "macos", "windows"] as const).map((os) => (
            <Optional
              key={os}
              path={["launch", "platform", os]}
              label={`Different values on ${os === "macos" ? "macOS" : os[0]!.toUpperCase() + os.slice(1)}`}
              create={() => ({})}
            >
              <Grid>
                <Text path={["launch", "platform", os, "executable"]} label="Executable" mono />
                <Chips path={["launch", "platform", os, "args"]} label="Arguments" />
                <div className="md:col-span-full">
                  <Chips
                    path={["launch", "platform", os, "required_files"]}
                    label="Required files"
                  />
                </div>
              </Grid>
            </Optional>
          ))}
        </div>
      </Group>
    </Section>
  );
}
