use crate::macros::string_enum;

string_enum!(PressMotion { Still = "still", Bounce = "bounce" } default Still);
string_enum!(ReduceMotion { System = "system", On = "on", Off = "off" } default System);
string_enum!(FolderStyle { Profile = "profile", Neutral = "neutral" } default Profile);
string_enum!(LiveFolderIcon { Folder = "folder", Service = "service" } default Folder);
