// Two languages, chosen by the browser unless the user has a say.

const en = {
  tagline: "Talk over plain HTTP",
  user: "User name",
  password: "Password",
  login: "Log in",
  register: "Create account",
  toRegister: "No account yet? Create one",
  toLogin: "Have an account? Log in",
  passwordHint: "At least 8 characters",
  serverIs: "Your server is {domain}",
  offline: "No connection. Trying again…",
  search: "Search",
  newChat: "New conversation",
  settings: "Settings",
  back: "Back",
  close: "Close",
  cancel: "Cancel",
  save: "Save",
  retry: "Try again",
  nothingHere: "No conversations yet. Write to somebody or join a room.",
  nothingFound: "Nothing found",
  pickOne: "Pick a conversation",
  requests: "Contact requests",
  accept: "Accept",
  decline: "Decline",
  write: "Write a message",
  writeEdit: "Edit the message",
  send: "Send",
  attach: "Attach files",
  dropHere: "Drop files to send them",
  uploading: "Uploading…",
  tooBig: "{name} is larger than {limit}",
  reply: "Reply",
  edit: "Edit",
  retract: "Delete for everyone",
  retractSure: "Delete this message for everyone?",
  react: "React",
  edited: "edited",
  retracted: "Message deleted",
  unknownMessage: "an earlier message",
  failed: "Not delivered: {text}",
  sending: "Sending",
  sent: "Sent",
  read: "Read",
  newMessages: "New",
  loadMore: "Load earlier messages",
  toEnd: "To the latest messages",
  showImage: "Show image from {domain}",
  typingOne: "{names} is typing…",
  typingMany: "{names} are typing…",
  online: "Online",
  chat: "Free to chat",
  away: "Away",
  xa: "Not available",
  dnd: "Do not disturb",
  offlineState: "Offline",
  lastSeen: "Last seen {time}",
  availability: "Availability",
  statusText: "Status message",
  today: "Today",
  yesterday: "Yesterday",
  person: "Person",
  room: "Room",
  browse: "Browse rooms",
  addressOf: "Address",
  addressHint: "name or name@server.example",
  note: "Message with the request",
  startChat: "Write",
  addContact: "Add to contacts",
  requestSent: "Request sent",
  removeContact: "Remove from contacts",
  removeSure: "Remove {name} from contacts?",
  block: "Block",
  blockSure: "Block {name}? They will not be able to write to you.",
  blocked: "Blocked",
  unblock: "Unblock",
  closeChat: "Hide conversation",
  rename: "Name in your contacts",
  roomName: "Name",
  roomAddress: "Room address",
  topic: "Topic",
  roomOpen: "Anybody may join",
  roomListed: "Show in the list of rooms",
  create: "Create",
  join: "Join",
  joinHint: "Join a room by its address",
  leave: "Leave the room",
  leaveSure: "Leave {name}?",
  destroy: "Destroy the room",
  destroySure: "Destroy {name} for everybody? This cannot be undone.",
  invite: "Invite",
  invitesYou: "{name} invites you to {room}",
  notInRoom: "You are not in this room any more.",
  visitorOnly: "You may only read here.",
  members: "Members",
  details: "Details",
  owner: "owner",
  admin: "admin",
  member: "member",
  visitor: "visitor",
  banned: "banned",
  makeOwner: "Make owner",
  makeAdmin: "Make admin",
  makeMember: "Make member",
  makeVisitor: "Read only",
  kick: "Remove",
  ban: "Ban",
  unban: "Lift the ban",
  noRooms: "This server has no public rooms yet.",
  evCreated: "{who} created the room",
  evJoined: "{who} joined",
  evLeft: "{who} left",
  evKicked: "{by} removed {who}",
  evBanned: "{by} banned {who}",
  evUnbanned: "{by} lifted the ban of {who}",
  evRole: "{by} made {who} {role}",
  evConfig: "{by} changed the room settings",
  evDestroyed: "{by} destroyed the room",
  profile: "Profile",
  displayName: "Name",
  bio: "About",
  avatar: "Change picture",
  avatarRemove: "Remove picture",
  devices: "Devices",
  thisDevice: "this device",
  endSession: "Log out",
  security: "Password",
  oldPassword: "Current password",
  newPassword: "New password",
  changePassword: "Change password",
  passwordChanged: "Password changed. The other devices are logged out.",
  appearance: "Appearance",
  theme: "Theme",
  themeAuto: "As in the system",
  themeLight: "Light",
  themeDark: "Dark",
  language: "Language",
  notifications: "Desktop notifications",
  notificationsBlocked: "Blocked by the browser",
  logout: "Log out",
  file: "File",
};

export type Key = keyof typeof en;

const ru: Record<Key, string> = {
  tagline: "Общение поверх обычного HTTP",
  user: "Имя пользователя",
  password: "Пароль",
  login: "Войти",
  register: "Создать аккаунт",
  toRegister: "Нет аккаунта? Создайте",
  toLogin: "Есть аккаунт? Войдите",
  passwordHint: "Не меньше 8 символов",
  serverIs: "Ваш сервер — {domain}",
  offline: "Нет связи. Пробуем снова…",
  search: "Поиск",
  newChat: "Новый разговор",
  settings: "Настройки",
  back: "Назад",
  close: "Закрыть",
  cancel: "Отмена",
  save: "Сохранить",
  retry: "Повторить",
  nothingHere: "Пока нет разговоров. Напишите кому-нибудь или войдите в комнату.",
  nothingFound: "Ничего не нашлось",
  pickOne: "Выберите разговор",
  requests: "Запросы в контакты",
  accept: "Принять",
  decline: "Отклонить",
  write: "Написать сообщение",
  writeEdit: "Изменить сообщение",
  send: "Отправить",
  attach: "Прикрепить файлы",
  dropHere: "Отпустите файлы, чтобы отправить",
  uploading: "Загрузка…",
  tooBig: "{name} больше {limit}",
  reply: "Ответить",
  edit: "Изменить",
  retract: "Удалить у всех",
  retractSure: "Удалить это сообщение у всех?",
  react: "Реакция",
  edited: "изменено",
  retracted: "Сообщение удалено",
  unknownMessage: "более раннее сообщение",
  failed: "Не доставлено: {text}",
  sending: "Отправляется",
  sent: "Отправлено",
  read: "Прочитано",
  newMessages: "Новые",
  loadMore: "Показать более ранние",
  toEnd: "К последним сообщениям",
  showImage: "Показать картинку с {domain}",
  typingOne: "{names} печатает…",
  typingMany: "{names} печатают…",
  online: "В сети",
  chat: "Готов поболтать",
  away: "Отошёл",
  xa: "Недоступен",
  dnd: "Не беспокоить",
  offlineState: "Не в сети",
  lastSeen: "Был(а) в сети {time}",
  availability: "Доступность",
  statusText: "Текст статуса",
  today: "Сегодня",
  yesterday: "Вчера",
  person: "Человек",
  room: "Комната",
  browse: "Список комнат",
  addressOf: "Адрес",
  addressHint: "имя или имя@server.example",
  note: "Сообщение к запросу",
  startChat: "Написать",
  addContact: "Добавить в контакты",
  requestSent: "Запрос отправлен",
  removeContact: "Убрать из контактов",
  removeSure: "Убрать {name} из контактов?",
  block: "Заблокировать",
  blockSure: "Заблокировать {name}? Писать вам будет нельзя.",
  blocked: "Заблокированные",
  unblock: "Разблокировать",
  closeChat: "Скрыть разговор",
  rename: "Имя в ваших контактах",
  roomName: "Название",
  roomAddress: "Адрес комнаты",
  topic: "Тема",
  roomOpen: "Войти может любой",
  roomListed: "Показывать в списке комнат",
  create: "Создать",
  join: "Войти",
  joinHint: "Войти в комнату по адресу",
  leave: "Покинуть комнату",
  leaveSure: "Покинуть «{name}»?",
  destroy: "Уничтожить комнату",
  destroySure: "Уничтожить «{name}» для всех? Отменить это нельзя.",
  invite: "Пригласить",
  invitesYou: "{name} приглашает вас в «{room}»",
  notInRoom: "Вы больше не в этой комнате.",
  visitorOnly: "Здесь вам можно только читать.",
  members: "Участники",
  details: "Подробности",
  owner: "владелец",
  admin: "админ",
  member: "участник",
  visitor: "гость",
  banned: "забанен",
  makeOwner: "Сделать владельцем",
  makeAdmin: "Сделать админом",
  makeMember: "Сделать участником",
  makeVisitor: "Только чтение",
  kick: "Выгнать",
  ban: "Забанить",
  unban: "Снять бан",
  noRooms: "На этом сервере пока нет публичных комнат.",
  evCreated: "{who} создаёт комнату",
  evJoined: "{who} входит",
  evLeft: "{who} выходит",
  evKicked: "{by} выгоняет {who}",
  evBanned: "{by} банит {who}",
  evUnbanned: "{by} снимает бан с {who}",
  evRole: "{by} меняет роль {who}: {role}",
  evConfig: "{by} меняет настройки комнаты",
  evDestroyed: "{by} уничтожает комнату",
  profile: "Профиль",
  displayName: "Имя",
  bio: "О себе",
  avatar: "Сменить картинку",
  avatarRemove: "Убрать картинку",
  devices: "Устройства",
  thisDevice: "это устройство",
  endSession: "Завершить",
  security: "Пароль",
  oldPassword: "Текущий пароль",
  newPassword: "Новый пароль",
  changePassword: "Сменить пароль",
  passwordChanged: "Пароль изменён. Остальные устройства отключены.",
  appearance: "Вид",
  theme: "Тема",
  themeAuto: "Как в системе",
  themeLight: "Светлая",
  themeDark: "Тёмная",
  language: "Язык",
  notifications: "Уведомления на рабочем столе",
  notificationsBlocked: "Запрещены браузером",
  logout: "Выйти",
  file: "Файл",
};

export const LANGUAGES = { en: "English", ru: "Русский" } as const;
export type Language = keyof typeof LANGUAGES;

class Locale {
  language = $state<Language>(preferred());

  set(language: Language) {
    this.language = language;
    localStorage.setItem("language", language);
  }
}

function preferred(): Language {
  const saved = localStorage.getItem("language");
  if (saved === "en" || saved === "ru") return saved;
  return navigator.language.startsWith("ru") ? "ru" : "en";
}

export const locale = new Locale();

export function t(key: Key, values: Record<string, string> = {}): string {
  const template = (locale.language === "ru" ? ru : en)[key];
  return template.replace(/\{(\w+)\}/g, (_, name: string) => values[name] ?? "");
}

/** The region of the browser decides between 5:08 PM and 17:08, as long as the language agrees. */
function region(): string {
  const { language } = navigator;
  return language.startsWith(locale.language) ? language : locale.language;
}

export function clock(time: string | undefined): string {
  if (!time) return "";
  return new Date(time).toLocaleTimeString(region(), { hour: "2-digit", minute: "2-digit" });
}

export function day(time: string | undefined): string {
  const date = new Date(time ?? "");
  const now = new Date();
  if (date.toDateString() === now.toDateString()) return t("today");
  now.setDate(now.getDate() - 1);
  if (date.toDateString() === now.toDateString()) return t("yesterday");
  const year = date.getFullYear() === new Date().getFullYear() ? undefined : "numeric";
  return date.toLocaleDateString(region(), { day: "numeric", month: "long", year });
}

/** The time today, the date before that. */
export function moment(time: string | undefined): string {
  if (!time) return "";
  const date = new Date(time);
  if (date.toDateString() === new Date().toDateString()) return clock(time);
  return date.toLocaleDateString(region(), { day: "numeric", month: "short" });
}

export function bytes(size: number): string {
  const units = ["B", "KB", "MB", "GB"];
  const power = Math.min(units.length - 1, Math.floor(Math.log2(Math.max(size, 1)) / 10));
  const value = size / 1024 ** power;
  return `${value.toLocaleString(locale.language, { maximumFractionDigits: 1 })} ${units[power]}`;
}
