# Privacy

ClassicOMSI has no server, no accounts and no telemetry of its own. The "playing now" counter of
openOMSI is not used: no game started from a ClassicOMSI build is counted there.

Some functions reach services of others. What they see is your IP address and the request itself:

| Function | Who is asked | Switched off with |
| --- | --- | --- |
| Update check, list of broken versions | GitHub (`rafaelkaiz/ClassicOMSI`) | **Settings → General → Updates** |
| Plugin catalog, add-ons list, avatar and ambience packs | GitHub (repositories of `openOMSI-org`) | not opening those pages, or not downloading the packs |
| Community pictures of the loading screen | GitHub (`openOMSI-org/GameImages`) | pictures of your own, see [Loading screen](LOADING_SCREEN.md) |
| Public server list and the official openOMSI server | openOMSI's list service, the `ntfy.sh` relay | not opening **Multiplayer** |
| Joining or hosting a session | the host and the players of that session, and the tunnel or relay the host chose | not playing online |
| Identifier for bans | the servers you join; it is different for each server owner | **Settings → General** |
| Real weather, internet radio, Steam | the service you chose | the setting of each function |

Those services have their own rules; openOMSI's are at <https://openomsi.org/privacy/>.

Logs, crash reports and support packages stay on your computer until you send them yourself.
