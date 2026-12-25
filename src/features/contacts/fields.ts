import type { ContactFields_Serialize } from "@/lib/bindings";

export const NO_FIELDS: ContactFields_Serialize = {
  givenName: "",
  familyName: "",
  nickname: "",
  organization: "",
  jobTitle: "",
  emails: [],
  phones: [],
  addresses: [],
  birthday: "",
  notes: "",
};
