import { AlertTriangle, Boxes, GitFork, Package } from "lucide-react";

import {
  Check,
  CheckRow,
  Choice,
  Chips,
  Field,
  Grid,
  Group,
  ListEditor,
  nextId,
  Optional,
  Platforms,
  Section,
  Text,
  TextArea,
  useEditor,
  useValue,
} from "../fields";
import {
  COLORS,
  CONFLICTS,
  isObject,
  LAYOUTS,
  METADATA_FIELDS,
  METADATA_FORMATS,
  objList,
  OPENS_AS,
  PLACEHOLDERS,
  ROOTS,
  str,
  strList,
  UPDATE_PROVIDERS,
} from "../model";

const dropDot = (ext: string) => ext.replace(/^\*?\./, "");

export function ModsSection() {
  const { draft } = useEditor();
  const mods = isObject(draft.mods) ? draft.mods : {};
  const directory = str(mods.directory);
  const [installers, setInstallers] = useValue(["mods", "installers"]);
  const fomod = strList(installers).includes("fomod");
  return (
    <Section
      id="mods"
      title="Mods and deployment"
      icon={<Package />}
      description="Where mods go, how they are merged and which files are accepted."
      summary={directory ? `${directory} · ${str(mods.layout) || "folder"}` : "No directory"}
      tone={directory ? "default" : "warning"}
    >
      <Group
        title="Deployment"
        hint="Mods are linked into the game; original files are never overwritten."
      >
        <Grid>
          <Text
            path={["mods", "directory"]}
            label="Mods directory"
            required
            mono
            placeholder="Mods"
            hint="Relative to the game folder, or a placeholder path the plugin may write, such as {user}/Mods."
          />
          <Choice
            path={["mods", "layout"]}
            label="Layout"
            options={LAYOUTS}
            none="One folder per mod (default)"
          />
          <Choice
            path={["mods", "conflicts"]}
            label="When two mods share a file"
            options={CONFLICTS}
            none="Lower in the order wins (default)"
            hint="The user can change it per game."
          />
          <Field label="Installers">
            <CheckRow
              checked={fomod}
              label="FOMOD setup wizards"
              hint="Archives with fomod/ModuleConfig.xml open a wizard."
              onChange={(on) => setInstallers(on ? ["fomod"] : undefined)}
            />
          </Field>
        </Grid>
      </Group>

      <Group title="Accepted files" hint="Archives (.zip, .7z, .rar) are always accepted.">
        <Grid>
          <Chips
            path={["mods", "extensions"]}
            label="Loose file types"
            placeholder="package"
            hint="Each file becomes its own mod. Without the dot."
            transform={dropDot}
          />
          <Chips
            path={["mods", "inspect"]}
            label="Look inside these zip types"
            placeholder="jar"
            hint="Mod type patterns see their contents as a folder."
            transform={dropDot}
          />
          <div className="md:col-span-full">
            <Chips
              path={["mods", "ignore"]}
              label="Never import"
              placeholder="workshop-*"
              hint="Names in the mods folder that Scan for existing mods skips."
            />
          </div>
          <div className="md:col-span-full">
            <Check
              path={["mods", "accept_any"]}
              label="Accept any file"
              hint="For games whose mods can be anything. Nothing is marked as an unknown mod."
            />
          </div>
        </Grid>
        <div className="mt-4">
          <Field label="Filters of the Install mod dialog">
            <ListEditor
              path={["mods", "file_types"]}
              addLabel="Add filter"
              empty="Only All supported files and Archives are offered."
              create={() => ({ name: "", extensions: [] })}
              title={(item) => (
                <span>
                  {str(item.name) || "Filter"}{" "}
                  <span className="font-mono text-xs text-muted">
                    {strList(item.extensions)
                      .map((e) => `.${e}`)
                      .join(" ")}
                  </span>
                </span>
              )}
            >
              {(path) => (
                <Grid>
                  <Text
                    path={[...path, "name"]}
                    label="Name"
                    required
                    placeholder="Sims 4 packages (CC)"
                  />
                  <Chips
                    path={[...path, "extensions"]}
                    label="Extensions"
                    placeholder="package"
                    transform={dropDot}
                  />
                </Grid>
              )}
            </ListEditor>
          </Field>
        </div>
      </Group>

      <Group
        title="File associations"
        hint="Files that a double click in the system opens with Modwake, as if picked with Install mod. The user turns each one on in Manage game."
      >
        <ListEditor
          path={["file_associations"]}
          addLabel="Add file type"
          empty="No file types."
          create={() => ({ extension: "", name: "" })}
          title={(item) => (
            <span>
              {str(item.name) || "File type"}{" "}
              <span className="font-mono text-xs text-muted">
                {str(item.extension) && `.${str(item.extension)}`}
              </span>
            </span>
          )}
        >
          {(path) => (
            <Grid>
              <Text
                path={[...path, "extension"]}
                label="Extension"
                required
                mono
                placeholder="ts4script"
                hint="Without the dot. Programs and common formats (zip, jar, txt) are refused."
              />
              <Text
                path={[...path, "name"]}
                label="Name"
                required
                placeholder="Sims 4 script mod"
              />
              <Choice path={[...path, "opens"]} label="Opens as" options={OPENS_AS} />
              <Text
                path={[...path, "mod_type"]}
                label="Mod type"
                mono
                hint="Optional. The mod type id to use when several accept the file."
              />
            </Grid>
          )}
        </ListEditor>
      </Group>

      <Group
        title="Mod details"
        hint="Read each mod's name, version, authors and icon from a file inside it. Files are tried in order; the first one a mod has wins. A part like *.jar is read inside the archive."
      >
        <ListEditor
          path={["mods", "metadata"]}
          addLabel="Add metadata file"
          empty="Mods show their folder name only."
          create={() => ({ file: "manifest.json", format: "json" })}
          title={(item) => (
            <span>
              <span className="font-mono text-[13px]">{str(item.file) || "file"}</span>{" "}
              <span className="text-xs uppercase text-muted">{str(item.format)}</span>
            </span>
          )}
        >
          {(path) => (
            <>
              <Grid>
                <Text
                  path={[...path, "file"]}
                  label="File"
                  required
                  mono
                  placeholder="manifest.json"
                  suggestions={[
                    "manifest.json",
                    "*/manifest.json",
                    "modinfo.lua",
                    "*.jar/fabric.mod.json",
                    "*.jar/META-INF/mods.toml",
                  ]}
                  hint="* matches any name: */manifest.json, *.jar/fabric.mod.json."
                />
                <Choice path={[...path, "format"]} label="Format" options={METADATA_FORMATS} />
              </Grid>
              <Field
                label="Keys in the file"
                hint="Dots go deeper: quilt_loader.metadata.name. Lists give their first item. Empty: the field's own name."
              >
                <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-5">
                  {METADATA_FIELDS.map((field) => (
                    <Text
                      key={field}
                      path={[...path, "fields", field]}
                      label={field}
                      placeholder={field}
                      mono
                    />
                  ))}
                </div>
              </Field>
              <Optional
                path={[...path, "update_keys"]}
                label="Link mods to their page online"
                hint="Modwake then looks for updates even for mods it did not download."
                create={() => ({ field: "UpdateKeys", providers: {} })}
              >
                <Grid cols={3}>
                  <Text
                    path={[...path, "update_keys", "field"]}
                    label="Field"
                    required
                    mono
                    placeholder="UpdateKeys"
                  />
                  {UPDATE_PROVIDERS.map((provider) => (
                    <Text
                      key={provider.value}
                      path={[...path, "update_keys", "providers", provider.value]}
                      label={`${provider.label} pattern`}
                      mono
                      placeholder={provider.value === "nexus" ? "Nexus:{id}" : "Modrinth:{id}"}
                    />
                  ))}
                </Grid>
              </Optional>
            </>
          )}
        </ListEditor>
      </Group>
    </Section>
  );
}

export function ModTypesSection() {
  const { draft } = useEditor();
  const types = objList(draft.mod_types);
  const choices = objList(draft.choices);
  const writes = isObject(draft.permissions) ? strList(draft.permissions.write) : [];
  const pathIds = objList(draft.paths).map((p) => `{${str(p.id)}}`);
  const installTargets = [
    ...new Set(["{game}", "{game}/Data", ...writes, ...pathIds, ...PLACEHOLDERS]),
  ];
  return (
    <Section
      id="modtypes"
      title="Mod types"
      icon={<Boxes />}
      description="Recognise kinds of mods by their files and send each one to its folder."
      summary={
        types.length === 0
          ? "Everything to the mods directory"
          : `${types.length} ${types.length === 1 ? "type" : "types"}`
      }
    >
      <p className="text-xs text-muted">
        Checked top to bottom when a mod is installed; the first one whose patterns match decides.{" "}
        <code>**</code> crosses folders, <code>{"{a,b}"}</code> lists alternatives, and matching
        ignores case.
      </p>
      <ListEditor
        path={["mod_types"]}
        addLabel="Add mod type"
        empty="Without mod types every mod goes to the mods directory."
        create={(items) => ({ id: nextId(items, "type"), detect: [], install_to: "{game}" })}
        title={(item) => <ModTypeTitle item={item} />}
      >
        {(path, item) => {
          const target = str(item.install_to);
          const allowed =
            !target || target.startsWith("{game}") || writes.some((w) => target.startsWith(w));
          return (
            <>
              <Grid>
                <Text path={[...path, "id"]} label="Id" required mono />
                <Text
                  path={[...path, "name"]}
                  label="Label"
                  placeholder="F4SE"
                  hint="Shown under the mod name. Empty: no label."
                />
                <Text
                  path={[...path, "color"]}
                  label="Label color"
                  placeholder="accent"
                  suggestions={COLORS.map((c) => c.value)}
                  hint="accent, success, warning, danger or any CSS color."
                />
                <Choice
                  path={[...path, "choice"]}
                  label="Choice"
                  none="None"
                  options={choices.map((c) => ({
                    value: str(c.id),
                    label: str(c.name) || str(c.id),
                  }))}
                  hint="Types of one choice accept the same mods; the user's answer decides."
                />
              </Grid>
              <Chips
                path={[...path, "detect"]}
                label="Detect with patterns"
                required
                placeholder="**/*.esp"
                hint="Globs on the files of the mod."
              />
              <Grid>
                <Choice
                  path={[...path, "root"]}
                  label="Folder that becomes the mod"
                  options={ROOTS}
                  none="As is (default)"
                />
                <Text
                  path={[...path, "install_to"]}
                  label="Install to"
                  required
                  mono
                  suggestions={installTargets}
                  hint="Starts with {game} or a folder in write permissions. {mod} is the mod's folder name."
                />
              </Grid>
              {!allowed && (
                <p className="flex items-center gap-2 text-xs text-warning">
                  <AlertTriangle className="size-3.5" />
                  {target} is outside the game. Add its folder to the write permissions.
                </p>
              )}
              <Platforms path={[...path, "platforms"]} />
            </>
          );
        }}
      </ListEditor>
    </Section>
  );
}

function ModTypeTitle({ item }: { item: Record<string, unknown> }) {
  const color = typeof item.color === "string" ? item.color : "";
  const tone =
    color === "accent" || !color
      ? "var(--mw-accent-soft)"
      : ["success", "warning", "danger"].includes(color)
        ? `var(--mw-${color})`
        : color;
  return (
    <span className="flex items-center gap-2">
      {typeof item.name === "string" && item.name ? (
        <span
          className="rounded-md px-1.5 py-px text-[11px]"
          style={{ color: tone, background: "rgb(255 255 255 / 0.06)" }}
        >
          {item.name}
        </span>
      ) : null}
      <span className="font-mono text-[13px]">{typeof item.id === "string" ? item.id : ""}</span>
      <span className="truncate font-mono text-xs text-muted">
        {typeof item.install_to === "string" ? `→ ${item.install_to}` : ""}
      </span>
    </span>
  );
}

export function ChoicesSection() {
  const { draft } = useEditor();
  const choices = objList(draft.choices);
  const types = objList(draft.mod_types);
  return (
    <Section
      id="choices"
      title="Choices"
      icon={<GitFork />}
      description="Questions for mods that several mod types accept, such as which loader gets them."
      summary={choices.length > 0 ? `${choices.length}` : undefined}
    >
      <ListEditor
        path={["choices"]}
        addLabel="Add choice"
        empty="No choices. Add one when two mod types accept the same mods."
        create={(items) => ({ id: nextId(items, "loader"), name: "" })}
        title={(item) => (
          <span>
            {str(item.name) || str(item.id)}{" "}
            <span className="text-xs text-muted">
              {types.filter((t) => t.choice === item.id).length} mod types
            </span>
          </span>
        )}
      >
        {(path, item) => {
          const options = types
            .filter((t) => t.choice === item.id)
            .map((t) => ({ value: str(t.id), label: str(t.name) || str(t.id) }));
          return (
            <>
              <Grid>
                <Text path={[...path, "id"]} label="Id" required mono />
                <Text path={[...path, "name"]} label="Name" required placeholder="Mod loader" />
              </Grid>
              <TextArea path={[...path, "description"]} label="Description" rows={2} />
              <Choice
                path={[...path, "default"]}
                label="Default answer"
                none="Ask at each install"
                options={options}
                hint={
                  options.length === 0
                    ? "Give mod types this choice to offer them here."
                    : undefined
                }
              />
            </>
          );
        }}
      </ListEditor>
    </Section>
  );
}
