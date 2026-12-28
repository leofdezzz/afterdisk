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
  live: "Now", liveOff: "Live activity is off",
  liveHow: "Turn it on to see files appear, grow and disappear in this location while Afterdisk is open.",
  liveStart: "Follow live", liveStop: "Stop following", liveStarting: "Reading the current state…",
  liveSample: "Sample data has no live activity.", liveSince: "Since {time}", liveQuiet: "Nothing has changed yet.",
  counts: "{c} created, {m} modified, {r} removed", busiest: "Busiest folders", lately: "Latest",
  openIn: "open in {who} ({pid})", recovered: "found by a rescan", recoveries: "Some notifications were lost and recovered with a rescan, so some times are approximate.",
  polling: "Live notifications are not available, so changes are looked for every few seconds. {why}",
  alerts: "Unusual activity", alertGrowth: "{n} added within a minute", alertDeletions: "{n} files deleted within seconds",
  notifyMe: "Notify me about unusual activity", notifyHow: "Applies to the location that is followed live.",
  growthAlert: "Growth in one minute", removedAlert: "Files deleted in ten seconds",
  trace: "GhostTrace", traceTitle: "What does it leave behind?",
  traceHow: "Start recording, install or run a program, then finish. You get a list of every file that changed meanwhile, and of new services, start-up entries, packages and settings.",
  traceName: "What are you about to install or run?", traceWhere: "Where to look", traceSystem: "The whole system",
  traceStart: "Start recording", tracePrivacy: "Nothing is blocked, sent or undone. The only file contents read are the system's lists of environment variables, and only their names are kept.",
  traceStarting: "Recording the state before…", traceFinishing: "Comparing before and after…",
  traceGo: "Recording. Install or run the program now, then come back.", traceFinish: "Finish and show report",
  traceAll: "Everything that changes, including what other programs do. The report tells them apart where it can.",
  traceDiscard: "Discard recording", traceDiscardSure: "Discard it? Files are not touched.",
  sessions: "Sessions", newSession: "New recording", recordingNow: "Recording…", untitled: "Untitled session", backToMap: "Back to the map",
  unfinished: "This session began on {date} and was interrupted, perhaps by a restart. The state before is safe, so it can still be finished. The report will include everything that changed until now.",
  traceFinishNow: "Finish now", deleteSession: "Delete session", deleteSessionSure: "Delete its records? The files it lists are not touched.",
  traceCaveat: "These changes happened during the session. That alone does not prove who made them.",
  traceNotLive: "These changes happened between start and finish. The session was not followed live throughout, so there is no chronology or process information.",
  systemChanges: "System", systemNone: "No new services, start-up entries, packages or settings.",
  traceFiles: "Files", chronology: "Chronology", chronoLabel: "Bytes added and freed over time, {n} added in total", eventList: "{n} events",
  transient: "Existed only for a while", transientHow: "Created and removed before the session ended.",
  background: "Probably unrelated", backgroundHow: "Files that were already changing before the session, or that a program already running had open.",
  backgroundShow: "{n} changes, {size}",
  residue: "What is left?", residueHow: "After uninstalling, check which of the created items still exist. Nothing is deleted.",
  residueCheck: "Check now", residueNone: "Nothing that the session created is left.", residueSome: "{size} in {files} is still there",
  "r_written-by-command": "written by the command", "r_writer-started-during": "new process",
  "r_writer-running-before": "process already running", "r_active-before": "already changing before", r_observed: "changed during the session",
  a_service: "service", "a_enabled-service": "service starts by itself", a_startup: "starts at login", a_package: "package",
  a_application: "application menu", "a_scheduled-task": "scheduled task", a_environment: "environment variable",
  "a_path-entry": "PATH folder", "a_shell-startup": "shell start-up file", "a_registry-key": "registry key",
  k_trace: "GhostTrace",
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
  live: "Ahora", liveOff: "La actividad en vivo está desactivada",
  liveHow: "Actívala para ver cómo aparecen, crecen y desaparecen archivos en esta ubicación mientras Afterdisk está abierto.",
  liveStart: "Seguir en vivo", liveStop: "Dejar de seguir", liveStarting: "Leyendo el estado actual…",
  liveSample: "Los datos de ejemplo no tienen actividad en vivo.", liveSince: "Desde las {time}", liveQuiet: "Todavía no ha cambiado nada.",
  counts: "{c} creados, {m} modificados, {r} eliminados", busiest: "Carpetas con más actividad", lately: "Lo último",
  openIn: "abierto en {who} ({pid})", recovered: "encontrado al volver a escanear", recoveries: "Se perdieron avisos y se recuperaron volviendo a escanear, así que algunas horas son aproximadas.",
  polling: "Los avisos en vivo no están disponibles, así que se buscan cambios cada pocos segundos. {why}",
  alerts: "Actividad inusual", alertGrowth: "{n} añadidos en un minuto", alertDeletions: "{n} archivos eliminados en segundos",
  notifyMe: "Avisarme si hay actividad inusual", notifyHow: "Se aplica a la ubicación que se sigue en vivo.",
  growthAlert: "Crecimiento en un minuto", removedAlert: "Archivos eliminados en diez segundos",
  trace: "GhostTrace", traceTitle: "¿Qué deja a su paso?",
  traceHow: "Empieza a grabar, instala o ejecuta un programa y termina. Obtendrás la lista de todos los archivos que han cambiado entretanto y de los nuevos servicios, elementos de inicio, paquetes y ajustes.",
  traceName: "¿Qué vas a instalar o ejecutar?", traceWhere: "Dónde mirar", traceSystem: "Todo el sistema",
  traceStart: "Empezar a grabar", tracePrivacy: "No se bloquea, envía ni deshace nada. El único contenido que se lee son las listas de variables de entorno del sistema, y solo se guardan los nombres.",
  traceStarting: "Guardando el estado inicial…", traceFinishing: "Comparando el antes y el después…",
  traceGo: "Grabando. Instala o ejecuta el programa ahora y vuelve después.", traceFinish: "Terminar y ver el informe",
  traceAll: "Todo lo que cambia, también por otros programas. El informe los distingue cuando es posible.",
  traceDiscard: "Descartar grabación", traceDiscardSure: "¿Descartarla? Los archivos no se tocan.",
  sessions: "Sesiones", newSession: "Nueva grabación", recordingNow: "Grabando…", untitled: "Sesión sin nombre", backToMap: "Volver al mapa",
  unfinished: "Esta sesión empezó el {date} y se interrumpió, quizá por un reinicio. El estado inicial está a salvo, así que aún se puede terminar. El informe incluirá todo lo que ha cambiado hasta ahora.",
  traceFinishNow: "Terminar ahora", deleteSession: "Eliminar sesión", deleteSessionSure: "¿Eliminar sus registros? Los archivos que enumera no se tocan.",
  traceCaveat: "Estos cambios ocurrieron durante la sesión. Eso por sí solo no demuestra quién los hizo.",
  traceNotLive: "Estos cambios ocurrieron entre el inicio y el final. La sesión no se siguió en vivo todo el tiempo, así que no hay cronología ni información de procesos.",
  systemChanges: "Sistema", systemNone: "Sin nuevos servicios, elementos de inicio, paquetes ni ajustes.",
  traceFiles: "Archivos", chronology: "Cronología", chronoLabel: "Bytes añadidos y liberados a lo largo del tiempo, {n} añadidos en total", eventList: "{n} eventos",
  transient: "Existieron solo un rato", transientHow: "Se crearon y se eliminaron antes de terminar la sesión.",
  background: "Probablemente ajeno", backgroundHow: "Archivos que ya estaban cambiando antes de la sesión o que tenía abiertos un programa que ya se estaba ejecutando.",
  backgroundShow: "{n} cambios, {size}",
  residue: "¿Qué queda?", residueHow: "Después de desinstalar, comprueba qué elementos creados siguen existiendo. No se elimina nada.",
  residueCheck: "Comprobar ahora", residueNone: "No queda nada de lo que se creó en la sesión.", residueSome: "Siguen ahí {size} en {files}",
  "r_written-by-command": "escrito por el comando", "r_writer-started-during": "proceso nuevo",
  "r_writer-running-before": "proceso que ya se ejecutaba", "r_active-before": "ya cambiaba antes", r_observed: "cambió durante la sesión",
  a_service: "servicio", "a_enabled-service": "servicio que arranca solo", a_startup: "se inicia con la sesión", a_package: "paquete",
  a_application: "menú de aplicaciones", "a_scheduled-task": "tarea programada", a_environment: "variable de entorno",
  "a_path-entry": "carpeta en PATH", "a_shell-startup": "archivo de inicio del shell", "a_registry-key": "clave del registro",
  k_trace: "GhostTrace",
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
export const clock = (ts: number) =>
  new Date(ts * 1000).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit", second: "2-digit" });
/** 4:05 or 1:02:09 */
export function elapsed(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const two = (n: number) => String(n).padStart(2, "0");
  const h = Math.floor(s / 3600);
  const m = Math.floor(s / 60) % 60;
  return h ? `${h}:${two(m)}:${two(s % 60)}` : `${m}:${two(s % 60)}`;
}
