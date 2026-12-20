# MSI Center voor CachyOS

Een kleine, snelle app voor je **MSI Stealth 15 A13VF**: prestaties, fans, batterij en sensoren in één rustig venster.

- Start in ongeveer 0,2 seconde en gebruikt ongeveer 22 MB geheugen (26 MB als de NVIDIA-kaart wakker is).
- Draait niet op de achtergrond. Sluit je het venster, dan is de app echt weg.
- Meet alleen als het venster open en zichtbaar is.
- Maakt de NVIDIA-kaart nooit wakker: slaapt de GPU, dan staat er "Slaapt".
- Alle instellingen gaan via de officiële `msi-ec`-driver. De app schrijft nooit zelf naar de EC-chip.

## Wat kan de app?

| Scherm | Wat je ziet / doet |
|---|---|
| **Overzicht** | CPU (gebruik per kern, kloksnelheid, temperatuur, vermogen), GPU, geheugen, fans, batterij, schijven en netwerk, met grafiekjes van de laatste minuut |
| **Prestaties** | Shift mode (Eco / Comfort / Turbo), fan mode, Cooler Boost, GPU-modus |
| **Batterij** | Laadlimiet (60 / 80 / 100 % of het schuifje), Super Battery |
| **Systeem** | Webcam aan/uit, Fn- en Windows-toets wisselen, toetsenbordverlichting |
| **Audio** | Razer Barracuda X Chroma: batterij, volume, equalizer, verlichting, sidetone, automatisch uit |
| **Instellingen** | Profielen (Gamen / Werk / Stil, ook met EQ en verlichting), accentkleur, starten bij inloggen, instellingen terugzetten na opstarten |

Ga met je muis over een **?** voor een korte uitleg onderaan het venster.

## De Audio-tab (Razer Barracuda X Chroma)

Werkt via de **USB-dongle** (2.4 GHz). Razer-software, OpenRazer of OpenRGB is niet nodig.

- **Equalizer:** 10 banden van 31 Hz tot 16 kHz (±12 dB), zes vaste presets en je eigen presets. Hij werkt alleen op de koptelefoon, nooit op je speakers, en blijft werken als de app dicht is.
- **Verlichting:** vaste kleur, ademen, spectrum, golf of uit, met helderheid.
- **Sidetone:** hoor je eigen stem, met 16 niveaus. De koptelefoon onthoudt dit zelf.
- **Automatisch uitschakelen:** na 15 of 30 minuten, of nooit. Ook dit onthoudt de koptelefoon zelf.
- **Batterij:** percentage, opladen ja/nee en een melding bij 15 %.
- **Profielen:** zet je EQ en verlichting goed en klik bij Instellingen op "Bewaar huidige".

**Wat niet kan, en waarom**

| Wat | Waarom niet |
|---|---|
| Ademen, spectrum en golf als de app dicht is | De koptelefoon kent deze effecten zelf niet. De app stuurt elke kleur apart. Na het sluiten zie je de vaste kleur. |
| Verlichting terugzetten en batterijmelding als de app dicht is | Daarvoor zou er altijd iets op de achtergrond moeten draaien. |
| Instellen via Bluetooth | De bekende commando's werken alleen via de dongle. |
| Zien of de koptelefoon uit staat of op Bluetooth zit | De dongle meldt in beide gevallen hetzelfde. |
| THX / 7.1-geluid | Dat is Windows-software van Razer. |

De EQ-presets van Razer zelf (Game, Music, Movie) zet de app uit, zodat je geen twee equalizers over elkaar hoort.
De stand bekijken in de terminal kan ook: `msi-center --headset`.

## Installeren

Eenmalig nodig (heb je al gedaan): de driver `msi-ec-dkms-git` en Rust (`sudo pacman -S --needed rust`).

1. Bouw en installeer de app:
   ```bash
   ./install.sh
   ```
2. Installeer het systeemdeel. Dit geeft de app rechten en zet de opstart-service klaar:
   ```bash
   sudo ./system/install-system.sh
   ```
3. **Log uit en weer in.** Daarna staat **MSI Center** in het startmenu.

## Updaten

Na een wijziging in de code start je gewoon opnieuw `./install.sh`.

## Verwijderen

```bash
./uninstall.sh
```

Dit haalt alles weg wat in de lijst hieronder staat en vraagt om je wachtwoord voor het systeemdeel.
De driver en Rust blijven staan. Wil je die ook weg:
```bash
sudo pacman -R msi-ec-dkms-git rust
```

## Wat wordt er op je systeem gezet?

**In je eigen map (zonder sudo):**
- `~/.local/bin/msi-center`: de app
- `~/.local/share/applications/msi-center.desktop`: het item in het startmenu
- `~/.local/share/applications/msi-center-cycle-shift.desktop` en een regel in `~/.config/kglobalshortcutsrc`: de sneltoets Meta+Alt+M
- `~/.local/share/icons/hicolor/scalable/apps/msi-center.svg`: het icoon
- `~/.config/msi-center/settings`: je accentkleur, verlichting, EQ, eigen presets en profielen
- `~/.config/msi-center/backup/`: de EQ die je vóór deze app had. `uninstall.sh` zet hem terug
- `~/.config/pipewire/filter-chain.conf.d/msi-center-headset-eq.conf`: de equalizer. PipeWire laadt hem via de standaardservice `filter-chain`
- `~/.config/autostart/msi-center.desktop`: alleen als je "Starten met het systeem" aanzet

**Systeem (via `sudo ./system/install-system.sh`):**
- Groep `msi`, met jouw account als lid
- `/etc/udev/rules.d/99-msi-center.rules`: geeft groep `msi` schrijfrecht op alleen de msi-ec-instellingen, de laadlimiet en de toetsenbordverlichting, plus leesrecht op het CPU-vermogen
- `/etc/udev/rules.d/70-msi-center-headset.rules`: laat jou (zonder root) praten met alleen deze koptelefoon
- `/usr/local/lib/msi-center/msi-center-apply`: het hulpscript voor die rechten en het terugzetten
- `/etc/systemd/system/msi-center-restore.service`: draait één keer bij het opstarten, zet je laatste keuzes terug en stopt
- `/var/lib/msi-center/state`: je laatste keuzes (shift mode, laadlimiet enz.)
- `/usr/local/lib/msi-center/msi-center-gpumode` en `/usr/share/polkit-1/actions/org.msicenter.gpumode.policy`: alleen voor het wisselen van de GPU-modus (vraagt altijd je wachtwoord)

## GPU-modus

- **Hybride** (standaard): het scherm loopt via Intel en de NVIDIA-kaart springt bij als een game hem nodig heeft. Daarna gaat hij vanzelf weer slapen.
- **Alleen Intel**: de NVIDIA-kaart gaat helemaal uit. Dat is het zuinigst, maar je kunt dan niet gamen op de RTX.
- **Alleen NVIDIA** gaat via de MUX-switch. Op Linux kan dat alleen veilig in het BIOS, als die optie er is.

Om te kunnen wisselen heb je `envycontrol` nodig:
```bash
paru -S envycontrol
```
Na het wisselen moet je herstarten.

## Sneltoets

**Meta+Alt+M** wisselt naar de volgende shift mode (Eco → Comfort → Turbo) en toont een korte melding rechtsonder.
De Meta-toets is de Windows-toets.

Andere toets kiezen: Systeeminstellingen → Sneltoetsen → zoek "MSI Center".
Uit de terminal werkt het ook: `msi-center --cycle-shift` of `msi-center --shift turbo`.

## Voor nieuwsgierigen

- Rust + Slint, met een software-renderer: geen OpenGL, dus de NVIDIA-GPU wordt nooit gewekt.
- NVML (`libnvidia-ml`) wordt alleen geladen als de GPU al wakker is, en na elke meting weer losgelaten. Dat scheelt ruim 20 MB. Na een paar seconden 0 % gebruik laat de app hem 20 seconden met rust, zodat hij kan inslapen.
- Code: `src/` (Rust), `ui/app.slint` (interface), `system/` (rechten en opstart-service).
- Opstarttijd meten: `MSI_CENTER_BENCH=1 msi-center`
