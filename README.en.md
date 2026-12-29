# T8-Lan

[Nederlands](README.md) · **English**

**T8-Lan** is a free, compact network toolbox for installers. Change the IP settings of your network
card in seconds (fixed ↔ DHCP), scan every device on the network with one click and run live ping
tests, all from a small window in the Windows system tray.

Made by **Turn8.io** - *improving saves time*.

## ⬇️ Download

### ▶︎ [Download T8-Lan for Windows](https://github.com/turn8io/T8-Lan/releases/download/v0.6.4/T8-Lan-v0.6-setup.exe)

The link downloads the installer (`T8-Lan-v0.6-setup.exe`) **straight away**. Double-click and install;
Windows asks for permission and names **Turn8.io BV** as the publisher. Windows 10/11, a little over
1 MB. No account, no telemetry, no cloud.

**Stuck?** See [First time](#first-time) and [Stuck?](#stuck)

---

## First time

1. **Open the window.** T8-Lan starts without a window. Click the yellow T8 icon at the bottom right,
   next to the clock. If you do not see it, click the small arrow **^** next to the clock first; you can
   drag the icon out of there so it always stays in view. Or open T8-Lan again from Start.
2. **Find the tabs.** The top row only shows pictures. Hold the mouse over one to see its name. From
   left to right: Adapter, Network, DHCP, WiFi, DNS, Ping, Settings and About.
3. **Choose your network card** on the **Adapter** tab: Ethernet for the cable, or WiFi. A card with a
   green dot is connected. Almost everything in T8-Lan works on the card you choose here.

The **cross only hides** the window; T8-Lan and any DHCP server or hotspot keep running. To really stop:
right-click the icon, **Quit**.

---

## Stuck?

### I want to reach a camera or recorder with a fixed address

Your PC needs an address that matches: the first three numbers the same, the last one different.

1. Find the address of the device on its label or in its manual. For example `192.168.1.64`.
2. Connect the device and choose the card with the cable on the **Adapter** tab.
3. Type for example `192.168.1.10` at **Set IP** and press Enter.
4. Click **Scan network** on the **Network** tab. If the device has a yellow web icon, click it to open
   the device.

Your internet may be gone in the meantime. Done? Click **Switch to DHCP**.

### At home or in the office I suddenly have no internet

A fixed address stays, even after you quit T8-Lan or restart the PC. Click **Switch to DHCP** on the
**Adapter** tab. Right-clicking the icon works too.

### Websites do not open with a fixed address

Usually the DNS server is missing or the gateway is wrong. Turn on **DNS with fixed IP** on the **DNS**
tab and then set the fixed address **again**; on a card that is already set, nothing changes otherwise.
Also check the gateway: that is the address of the router, often ending in `.1` or `.254`.

### It says "No IP received"

The card is on DHCP, but nobody hands out an address. That is normal when you connect a device directly.
Choose a fixed address (see above) or use the [DHCP server](docs/dhcp.md#english). If you are on a network
with a router, check the cable and click **Request again**.

### The scan does not find my device

- The scan searches the network of the card on the **Adapter** tab. If that says WiFi while the device is
  on the cable, choose the other card first.
- If the device has an address in another range, first give your PC an address that matches it.
- Just switched on? Wait a minute or two and scan again.

### The DHCP server is running, but no device appears

Only a device that asks for an address itself shows up in the list. A device with a fixed address never
does; reach it at that fixed address. If it does ask for an address, unplug its power and plug it back in.

### The hotspot does not turn on

- If the switch is grey, turn off the **DHCP server** first. The hotspot starts its own.
- Turn on WiFi in Windows and turn off the **Mobile hotspot** of Windows.
- At **WiFi card**, choose **Automatic** or try another card. Not every WiFi card can make a hotspot.
- You can only change the fields while the hotspot is off.
- The hotspot password is shown in the window at **Password**. At the first start this PC got its own random
  password, such as `k7mp-2wqa-x9fd`. Type it on the device that connects. It belongs to this PC: another
  PC with T8-Lan has another password.
- The password is readable in the settings of T8-Lan on this PC (`%APPDATA%\io.turn8.t8lan`). Anyone who
  works with your account on this PC can see it.
- A new password: type another one at **Password**. For a new random one, enter `T8online` and restart
  T8-Lan. Connect your devices again afterwards.
- Does T8-Lan say **Choose your own password first**? Then **Password** says `T8online`. That password is in
  this manual, so everyone knows it, and the hotspot does not start with it. Enter your own password (8 to
  63 characters, no accented letters) and turn the hotspot on again.

### My WiFi rule does nothing, or changes the wrong card

A rule looks at your WiFi, but changes the card chosen on the **Adapter** tab. Choose your WiFi card there if
the rule is meant for WiFi. The name must match exactly, including capitals. The rule only works when you
connect to that network again, and then within about five seconds.

### The dot is red, but the network works

Red means that the DNS server on the internet does not answer. On a separate network without internet that is
normal. Some company networks block this check too.

### My address suddenly changed

- An address in the list at **Set IP** is **applied right away** when you click it.
- **Ctrl + Alt + S** sets the top address of that list. On a new installation that is an example address.

Click the left arrow at the top to restore the previous setting. You can change or turn off the hotkeys at
**Settings**.

---

## What can T8-Lan do?

### Change IP settings in seconds

Choose your network card and see its **IP, subnet and gateway**. Switch to **DHCP** or set a **fixed IP** with
one click, even from the **right-click menu of the tray icon**.

| DHCP | Fixed IP |
|---|---|
| ![Adapter settings with DHCP](screenshots/Adapter%20DHCP%20en.png) | ![Adapter settings with a fixed IP](screenshots/Adapter%20Static%20en.png) |

- Click a value to copy it. With a fixed IP you can edit IP, subnet and gateway directly; an arrow switches the
  gateway between `.1` and `.254`.
- Before applying, T8-Lan checks whether another device already uses the address.
- **Recent addresses per card**, with a label per customer or location.
- **Restore** or **redo** the last change in the title bar.

### Network scan with device recognition

One click scans the local network and shows every used address **live**.

![Network scan with live brand and device recognition](screenshots/Network%20Scan%20en.png)

- **Cameras and recorders**: brand and exact type through **ONVIF**, **Hikvision SADP**, the MAC address and
  **Network Optix / Nx Witness**.
- **ATS alarm panels** (Aritech/Carrier): type, firmware and panel name.
- **Intercoms** without logging in: **2N** and **Zenitel/Stentofon**.
- **Devantech relay boards** (ETH002): type, hardware and firmware.
- The range follows the subnet mask of the card (up to /22). Choose **another range** with the triangle in the
  scan button, for example `192.168.101.1-254`. Such a scan goes through the router and may find less.
- If the scan cannot do something, T8-Lan says so above the list.
- Open a device in the browser, copy its address or ping it with one click.

### DHCP server and WiFi hotspot

![DHCP server with WiFi hotspot and assigned addresses](screenshots/DHCP%20Hotspot%20en.png)

For networks without a DHCP server, or a device on DHCP that you connect directly to your laptop. One switch
puts the card on **192.168.8.8** and hands out addresses from **192.168.8.100**, 50 by default.

- It only answers on the chosen card, never over WiFi or another card.
- **Never turn it on in an ordinary home or company network**: the router already hands out addresses there,
  and a second DHCP server can take the whole network down.
- Turning it on always shows a **warning**. If a **router** already hands out addresses, T8-Lan asks for an extra
  confirmation. If one appears later, the server turns itself off and shows a pop-up. See
  [DHCP server](docs/dhcp.md#english).
- When you turn it off, quit or remove T8-Lan or shut down the PC, the card gets its previous setting back. After a
  power failure that happens at the next start.
- **WiFi hotspot**: the same DHCP server behind your own WiFi network. After starting, T8-Lan checks that the
  hotspot really runs on the chosen card.
- **Share internet** (off by default) gives devices on the hotspot the internet connection of the PC.
  This only works when **Hyper-V** is switched on in Windows; Windows Home does not have it.

### Live ping test

![Live ping test with graph and figures](screenshots/Ping%20Test%20en.png)

Two pings per second to any address: **last, average, min/max and loss**, with a live graph.

### System tray and hotkeys

- **Left-click** opens the window; **right-click** shows DHCP and your recent fixed addresses.
- The dot on the icon: **green** is connected, **orange** unstable, **red** possibly no internet.
- Hotkeys from any program: **Ctrl + Alt + D** for DHCP and **Ctrl + Alt + S** for the top fixed address.

### WiFi rules and DNS

- Rules such as "connected to WiFi network **X** → switch to **DHCP** or fixed IP **Y**".
- **DNS with fixed IP** (off by default) also sets the DNS servers when you set a fixed address: Cloudflare,
  Google, OpenDNS, Quad9 or your own.
- After restoring a setting and after stopping the DHCP server, your own DNS servers come back as well. Only the
  ordinary ones (IPv4): set your own IPv6 servers and encrypted DNS in Windows yourself.

### Installation

- The app runs as an ordinary user and starts with Windows. A small helper, the Windows service
  **T8-Lan hulpdeel**, changes the network card; it only runs when needed. You only need an administrator to
  install, update or remove T8-Lan.
- Turn off starting with Windows at **Settings → Start with Windows**.
- **Six languages**: Dutch, English, German, French, Italian and Spanish.
- **Update notice**: when it starts, T8-Lan checks GitHub for a newer version. Open the downloaded file to update;
  your settings stay.

---

## Security

The source code is **fully visible** (source-available), so you can check that no data leaves your PC.

- No telemetry, no analytics, no calls to Turn8.io servers.
- Settings are stored locally in `%APPDATA%\io.turn8.t8lan\`.
- The only outgoing connections: your own ping or DNS target, the update check at the start (one request to the
  GitHub API, without data about you), the network scan, the DHCP server if you turn it on, and the WebView2
  installer on a first installation on Windows 10.

---

## Licence

**Proprietary, source-available** - see [LICENSE](LICENSE). The code is visible for transparency and inspection;
it is **not open source**. You may use the official, unchanged T8-Lan application for free, also commercially.
Copying, changing, making derived works, reusing code or redistributing is not allowed. Other use or licence
questions: info@turn8.io.

---

[**Turn8.io**](https://www.turn8.io) - *improving saves time*
