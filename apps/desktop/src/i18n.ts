const en = {
  tagline: "See what changed on your computer.",
  welcome: "Afterdisk remembers the shape of your storage, so you can go back and see what moved.",
  welcomeHow: "It reads names, sizes and dates. It never opens, changes or deletes your files, and nothing leaves this computer.",
  chooseStart: "Choose what to watch",
  home: "Home folder", chooseFolder: "Choose a folder…", trySample: "Explore a sample disk",
  sample: "Sample data", sampleLong: "Synthetic sample data, not your computer",
  freeOf: "{free} free of {total}",
  capture: "Capture now", capturing: "Capturing", pause: "Pause", resume: "Resume", cancel: "Cancel",
  paused: "Paused", files: "{n} files", file: "1 file", captured: "Captured. {delta} since the previous one.",
  capturedFirst: "First capture saved. Capture again later to see what changed.",
  autoOn: "Afterdisk will also capture daily while it is open. You can change this in Settings.",
  cancelled: "Capture cancelled. History was not changed.",
  story: "Story", changes: "Changes", contents: "Contents",
  sinceDate: "since {date}", fromTo: "{a} → {b}", noChange: "No change",
  where: "Where it happened", notes: "Worth knowing",
  quiet: "Nothing stands out in this period.",
  startPoint: "This is your starting point",
  startPointHow: "Install something, download something, or just wait. Then capture again and drag the timeline to see the difference.",
  sameMoment: "Both markers are on the same capture. Move one of them along the timeline to compare.",
  filter: "Filter: name, *.log, >100mb", created: "Created", removed: "Removed", modified: "Modified",
  moved: "Moved", unknown: "Unreadable", movedFrom: "from {path}",
  showing: "Showing {n} of {total}", noMatches: "No changes match.", nothingChanged: "Nothing changed here.",
  name: "Name", size: "Size", change: "Change", up: "Up one level", skipped: "skipped", unreadable: "unreadable",
  linked: "hard link, counted once", isNew: "new", gone: "gone", smaller: "Smaller items",
  regenerable: "Can be recreated", reveal: "Show in file manager", open: "Open", zoom: "Zoom in",
  colorChange: "Change", colorAge: "Age", legendAdded: "added", legendFreed: "freed", legendSame: "unchanged",
  legendRecent: "recent", legendOld: "over a year old",
  belowPeak: "{size} below peak",
  play: "Play", stop: "Stop", baseline: "Compare from", viewing: "Viewing",
  settings: "Settings", close: "Close", theme: "Appearance", system: "System", light: "Light", dark: "Dark",
  language: "Language", automatic: "Automatic captures while Afterdisk is open",
  never: "Off", hours6: "Every 6 hours", hours24: "Daily", hours168: "Weekly",
  retention: "Thin out old automatic captures",
  retentionHow: "Keeps all of the last {a} days, then one per day for {b} days, one per week for a year, and one per month after that. Captures you made or pinned always stay.",
  excludes: "Skip in {place}", excludesHow: "One per line: a name such as *.iso, or a full path. Applies from the next capture.",
  history: "History", historyAt: "{size} in {path}",
  thisCapture: "This capture", note: "Note", pin: "Keep forever", deleteCapture: "Delete this capture",
  deleteSure: "Delete from history? Files are not touched.", confirm: "Delete", keep: "Keep",
  forget: "Forget this location", forgetSure: "Delete its {n} captures? Files are not touched.",
  save: "Save", report: "Export report", anonymize: "Hide personal names", reportSaved: "Report saved.",
  issues: "{n} items could not be read", locations: "Locations", addLocation: "Watch another place",
  loading: "Reading history…", failed: "That did not work", retry: "Try again", dismiss: "Dismiss",
  shortcuts: "Keyboard",
  k_play: "Play or stop", k_step: "Previous or next capture", k_base: "Move the comparison start",
  k_up: "Up one level", k_filter: "Filter changes", k_capture: "Capture now", k_tabs: "Switch panel",
  i_forecast: "At the recent pace, storage fills up in about {days} days",
  i_forecastWhy: "{free} free, growing {rate} a day. Median trend of {n} captures; likely range {soon} to {late}.",
  i_beyond: "beyond a year",
  i_grew: "{who} grew by {delta}", i_shrank: "{who} shrank by {delta}", i_nowAt: "Now {size}, {days} later.",
  i_fast: "{who} is growing much faster than usual",
  i_fastWhy: "{now} a day lately, against a usual {usual}.",
  i_reclaim: "{size} of {what} can be recreated", i_dormant: "{size} of build output in projects idle for {days}+ days",
  i_unreadable: "{n} items could not be read, so totals are lower bounds",
  c_cache: "caches", c_build: "build output", c_dependencies: "dependencies", c_packages: "package downloads",
  c_temporary: "temporary files", c_trash: "trash", c_logs: "logs", c_models: "models", c_other: "data",
  days: "{n} days", mapLabel: "Map of {place}. The Contents panel lists the same information.",
  timelineLabel: "Size over time",
};
export type Key = keyof typeof en;

const es: Record<Key, string> = {
  tagline: "Mira qué ha cambiado en tu ordenador.",
  welcome: "Afterdisk recuerda la forma de tu almacenamiento para que puedas volver atrás y ver qué se movió.",
  welcomeHow: "Lee nombres, tamaños y fechas. Nunca abre, cambia ni borra tus archivos, y nada sale de este equipo.",
  chooseStart: "Elige qué observar",
  home: "Carpeta personal", chooseFolder: "Elegir una carpeta…", trySample: "Explorar un disco de ejemplo",
  sample: "Datos de ejemplo", sampleLong: "Datos sintéticos de ejemplo, no son de tu equipo",
  freeOf: "{free} libres de {total}",
  capture: "Capturar ahora", capturing: "Capturando", pause: "Pausar", resume: "Reanudar", cancel: "Cancelar",
  paused: "En pausa", files: "{n} archivos", file: "1 archivo", captured: "Captura guardada. {delta} desde la anterior.",
  capturedFirst: "Primera captura guardada. Captura de nuevo más adelante para ver qué ha cambiado.",
  autoOn: "Afterdisk también capturará a diario mientras esté abierto. Puedes cambiarlo en Ajustes.",
  cancelled: "Captura cancelada. El historial no ha cambiado.",
  story: "Resumen", changes: "Cambios", contents: "Contenido",
  sinceDate: "desde el {date}", fromTo: "{a} → {b}", noChange: "Sin cambios",
  where: "Dónde ha ocurrido", notes: "Conviene saber",
  quiet: "Nada destaca en este periodo.",
  startPoint: "Este es tu punto de partida",
  startPointHow: "Instala algo, descarga algo o simplemente espera. Después captura de nuevo y arrastra la línea temporal para ver la diferencia.",
  sameMoment: "Los dos marcadores están en la misma captura. Mueve uno por la línea temporal para comparar.",
  filter: "Filtrar: nombre, *.log, >100mb", created: "Creados", removed: "Eliminados", modified: "Modificados",
  moved: "Movidos", unknown: "Ilegibles", movedFrom: "desde {path}",
  showing: "Se muestran {n} de {total}", noMatches: "Ningún cambio coincide.", nothingChanged: "Aquí no ha cambiado nada.",
  name: "Nombre", size: "Tamaño", change: "Cambio", up: "Subir un nivel", skipped: "omitido", unreadable: "ilegible",
  linked: "enlace físico, contado una vez", isNew: "nuevo", gone: "eliminado", smaller: "Elementos menores",
  regenerable: "Se puede regenerar", reveal: "Mostrar en el gestor de archivos", open: "Abrir", zoom: "Ampliar",
  colorChange: "Cambio", colorAge: "Antigüedad", legendAdded: "añadido", legendFreed: "liberado", legendSame: "sin cambios",
  legendRecent: "reciente", legendOld: "más de un año",
  belowPeak: "{size} bajo el máximo",
  play: "Reproducir", stop: "Detener", baseline: "Comparar desde", viewing: "Viendo",
  settings: "Ajustes", close: "Cerrar", theme: "Apariencia", system: "Sistema", light: "Claro", dark: "Oscuro",
  language: "Idioma", automatic: "Capturas automáticas mientras Afterdisk está abierto",
  never: "No", hours6: "Cada 6 horas", hours24: "A diario", hours168: "Cada semana",
  retention: "Aligerar las capturas automáticas antiguas",
  retentionHow: "Conserva todas las de los últimos {a} días, después una al día durante {b} días, una por semana durante un año y una al mes a partir de ahí. Las que hagas o fijes tú se quedan siempre.",
  excludes: "Omitir en {place}", excludesHow: "Uno por línea: un nombre como *.iso o una ruta completa. Se aplica desde la próxima captura.",
  history: "Historial", historyAt: "{size} en {path}",
  thisCapture: "Esta captura", note: "Nota", pin: "Conservar siempre", deleteCapture: "Eliminar esta captura",
  deleteSure: "¿Eliminar del historial? Los archivos no se tocan.", confirm: "Eliminar", keep: "Conservar",
  forget: "Olvidar esta ubicación", forgetSure: "¿Eliminar sus {n} capturas? Los archivos no se tocan.",
  save: "Guardar", report: "Exportar informe", anonymize: "Ocultar nombres personales", reportSaved: "Informe guardado.",
  issues: "No se han podido leer {n} elementos", locations: "Ubicaciones", addLocation: "Observar otro lugar",
  loading: "Leyendo el historial…", failed: "No ha funcionado", retry: "Reintentar", dismiss: "Descartar",
  shortcuts: "Teclado",
  k_play: "Reproducir o detener", k_step: "Captura anterior o siguiente", k_base: "Mover el inicio de la comparación",
  k_up: "Subir un nivel", k_filter: "Filtrar cambios", k_capture: "Capturar ahora", k_tabs: "Cambiar de panel",
  i_forecast: "Al ritmo reciente, el disco se llenará en unos {days} días",
  i_forecastWhy: "{free} libres, con {rate} más al día. Tendencia mediana de {n} capturas; intervalo probable de {soon} a {late}.",
  i_beyond: "más de un año",
  i_grew: "{who} ha crecido {delta}", i_shrank: "{who} se ha reducido {delta}", i_nowAt: "Ahora {size}, {days} después.",
  i_fast: "{who} crece mucho más rápido de lo habitual",
  i_fastWhy: "{now} al día últimamente, frente a {usual} habituales.",
  i_reclaim: "{size} de {what} se pueden regenerar", i_dormant: "{size} de compilaciones en proyectos parados hace más de {days} días",
  i_unreadable: "No se han podido leer {n} elementos; los totales son mínimos",
  c_cache: "cachés", c_build: "compilaciones", c_dependencies: "dependencias", c_packages: "paquetes descargados",
  c_temporary: "archivos temporales", c_trash: "papelera", c_logs: "registros", c_models: "modelos", c_other: "datos",
  days: "{n} días", mapLabel: "Mapa de {place}. El panel Contenido muestra la misma información.",
  timelineLabel: "Tamaño a lo largo del tiempo",
};

let lang: "en" | "es" = "en";
export function setLanguage(l: string) {
  const wanted = l === "system" ? navigator.language : l;
  lang = wanted.startsWith("es") ? "es" : "en";
  document.documentElement.lang = lang;
}
export function t(key: Key, vars: Record<string, string | number> = {}): string {
  return (lang === "es" ? es : en)[key].replace(/\{(\w+)\}/g, (_, k) => String(vars[k] ?? ""));
}
const locale = () => (navigator.language.startsWith(lang) ? navigator.language : lang);

export function bytes(n: number): string {
  const units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
  let u = 0;
  let v = Math.abs(n);
  while (v >= 1023.5 && u < 5) { v /= 1024; u++; }
  const digits = u === 0 || v >= 99.95 ? 0 : v >= 9.995 ? 1 : 2;
  return `${v.toLocaleString(locale(), { minimumFractionDigits: digits, maximumFractionDigits: digits })} ${units[u]}`;
}
export const signed = (n: number) => (n === 0 ? bytes(0) : (n > 0 ? "+" : "−") + bytes(n));
export const fileCount = (n: number) => (n === 1 ? t("file") : t("files", { n: num(n) }));
export const num = (n: number) => Math.round(n).toLocaleString(locale());
export function date(ts: number, withTime = false): string {
  const d = new Date(ts * 1000);
  const year = d.getFullYear() === new Date().getFullYear() ? undefined : "numeric";
  return d.toLocaleString(locale(), {
    day: "numeric", month: "short", year,
    ...(withTime ? { hour: "2-digit", minute: "2-digit" } : {}),
  } as Intl.DateTimeFormatOptions);
}
export function span(seconds: number): string {
  const f = (n: number, unit: string) =>
    new Intl.NumberFormat(locale(), { style: "unit", unit, unitDisplay: "long", maximumFractionDigits: 0 }).format(n);
  if (seconds < 5400) return f(Math.max(1, Math.round(seconds / 60)), "minute");
  if (seconds < 129600) return f(Math.round(seconds / 3600), "hour");
  return f(Math.round(seconds / 86400), "day");
}
