"""Chooses which drivers and Wi-Fi firmware go in. Usage: pick_drivers.py <modules dir> <out dir> <kernel version>"""
import sys,os,subprocess,re,glob
ms,o,kv=sys.argv[1:]
alld={os.path.relpath(f,ms):f for f in glob.glob(ms+'/kernel/**/*.ko*',recursive=True)}
def info(f,k): return subprocess.run(['modinfo','-F',k,f],capture_output=True,text=True).stdout.split('\n')
name={os.path.basename(p).split('.ko')[0].replace('-','_'):p for p in alld}
def pick(pats): return {p for p in alld if any(re.match(x,p) for x in pats)}
core=pick([r'kernel/drivers/(hid/i2c-hid/|hid/hid-rmi\.|input/rmi4/|input/mouse/elan_i2c|mfd/intel-lpss|dma/idma64|pinctrl/intel/|i2c/busses/i2c-(i801|piix4|designware-pci)|i2c/i2c-smbus)',r'kernel/fs/efivarfs',r'kernel/drivers/hwmon/(coretemp|k10temp)\.',r'kernel/drivers/usb/(host|storage|common|core)/(?!.*(isp|r8a|sl811|max34|oxu|fotg|u132|c67|bcma|ssb))',r'kernel/drivers/ata/(ahci|libahci|libata|ata_piix|ata_generic|pata_acpi)\.',r'kernel/drivers/scsi/(sd_mod|scsi_mod|scsi_common)\.',r'kernel/drivers/mmc/(core|host/(sdhci|sdhci-pci|sdhci-acpi|rtsx_pci_sdmmc|rtsx_usb_sdmmc|cqhci)\.)',r'kernel/fs/(fat|exfat|nls/nls_(cp437|iso8859-1|utf8|ascii)|squashfs)',r'kernel/drivers/block/(loop|virtio_blk)\.',r'kernel/drivers/virtio/',r'kernel/drivers/hid/(hid|hid-generic|usbhid/usbhid|hid-hyperv|hid-apple|hid-logitech.*|hid-microsoft|hid-cherry|hid-multitouch|hid-lenovo)\.',r'kernel/drivers/input/(evdev|serio/|mouse/psmouse|keyboard/)',r'kernel/drivers/hv/hv_vmbus',r'kernel/drivers/scsi/(hv_storvsc|virtio_scsi)'])
extra=pick([r'kernel/drivers/powercap/(intel_rapl_common|intel_rapl_msr)\.',r'kernel/(drivers/firmware/efi|fs/pstore)/(efi-pstore|efi_pstore|pstore)\.',r'kernel/net/bluetooth/',r'kernel/drivers/net/wireguard/',r'kernel/drivers/bluetooth/(btusb|btintel|btmtk|btrtl|btbcm|btqca|ath3k|bfusb|bpa10x|hci_vhci|btmrvl|btmtksdio|btsdio)\.',r'kernel/sound/drivers/snd-aloop\.',r'kernel/drivers/cpufreq/(acpi-cpufreq|powernow-k8|pcc-cpufreq)\.',r'kernel/drivers/acpi/processor\.',r'kernel/drivers/media/(usb/uvc/|v4l2-core/|common/(videobuf2/|uvc)|mc/)',r'kernel/drivers/usb/serial/(usbserial|cp210x|ch341|ftdi_sio|pl2303|cdc_acm)\.',r'kernel/drivers/usb/class/(cdc-acm|usbtmc)\.',r'kernel/drivers/md/dm-(mod|crypt|zero)\.',r'kernel/(crypto|arch/x86/crypto)/.*(xts|af_alg|algif_skcipher|cryptd|essiv|cbc|ccm)',r'kernel/fs/(ext4|jbd2|mbcache|ntfs3|btrfs)',r'kernel/(lib|arch/x86/lib|crypto)/crc',r'kernel/drivers/net/wireless/(?!ti/|silabs|microchip|st/|quantenna)',r'kernel/drivers/net/ethernet/(intel/(e1000|e1000e|igb|igc|e100)[/.]|realtek|broadcom/(tg3|b44|bnx2)\.|atheros|marvell/(sky2|skge)|nvidia|amd/pcnet32|via|sis|dec/tulip|aquantia|jme)',r'kernel/drivers/net/(usb|phy|mdio)/',r'kernel/drivers/net/(virtio_net|vmxnet3|mii|hyperv)',r'kernel/net/(mac80211|wireless|rfkill|packet|ipv6/ipv6)',r'kernel/(crypto|arch/x86/crypto|lib/crypto)/.*(ccm|ctr|gcm|ghash|cmac|aes|gmac|arc4|michael|ecb|sha|hmac|poly1305|chacha|crc)',r'kernel/drivers/hid/',r'kernel/drivers/input/(touchscreen|mouse|tablet)/',r'kernel/drivers/i2c/(busses/i2c-(designware|i801|piix4|amd|hid|cht)|i2c-smbus)',r'kernel/drivers/mfd/intel-lpss',r'kernel/drivers/pinctrl/',r'kernel/drivers/acpi/(ac|battery|button|fan|thermal|video|platform_profile)\.',r'kernel/drivers/power/supply/',r'kernel/drivers/platform/x86/(ideapad|thinkpad|asus|dell|hp|acer|sony|toshiba|msi|lg|samsung|fujitsu|intel/(hid|vbtn|int)|wmi)',r'kernel/drivers/(bcma|ssb|misc/(cardreader|eeprom/eeprom_93cx6)|usb/(typec|serial/usb_wwan|class/cdc))',r'kernel/drivers/(bus/mhi|soc/qcom)'])
def close(s):
    st=list(s); out=set(s)
    while st:
        for line in info(alld[st.pop()],'depends'):
            for d in line.split(','):
                q=name.get(d.strip().replace('-','_'))
                if q and q not in out: out.add(q); st.append(q)
    return out
core=close(core); full=close(core|extra)
core|=close(pick([r'kernel/fs/(ext4|jbd2|mbcache)',r'kernel/drivers/nvme/host/nvme(-core)?\.',r'kernel/drivers/pci/controller/vmd\.',r'kernel/(lib|arch/x86/lib|crypto)/crc']))   # for a Wisp on the PC's own drive
full|=core
for base,s in ((f'{o}/root/lib/modules/{kv}',core),(f'{o}/drv/modules/{kv}',full)):
    for p in s:
        d=f'{base}/'+p.replace('.ko.xz','.ko'); os.makedirs(os.path.dirname(d),exist_ok=True)
        open(d,'wb').write(subprocess.check_output(['xz','-dc',alld[p]]))
    for f in ('modules.order','modules.builtin','modules.builtin.modinfo'): open(f'{base}/{f}','wb').write(open(f'{ms}/{f}','rb').read())
print('modules: start-up',len(core),'pack',len(full))
fw={}
for d in glob.glob('dl/x/firmware-*/usr/lib/firmware'):
    for r,_,fs in os.walk(d):
        for f in fs: fw[os.path.relpath(os.path.join(r,f),d)]=os.path.join(r,f)
want=set()
for x in info(alld[name['iwlwifi']],'firmware')+sum([info(alld[p],'firmware') for p in full if '/iwl' in p],[]):
    m=re.match(r'(.*-)(\d+)\.ucode$',x.strip())          # newest version this kernel can use
    if m:
        c=[(int(v),k) for k in fw if k.startswith(m[1]) and k.endswith('.ucode') and (v:=k[len(m[1]):-6]).isdigit() and int(v)<=int(m[2])]
        if c: want.add(max(c)[1])
for k in fw:
    if k.endswith('.pnvm') or re.match(r'(intel/ibt-(?!0093|0180|0190|0291)|mediatek/BT_RAM_CODE|rtl_bt/|qca/(rampatch_usb|nvm_usb)|rtlwifi|rtw88|rtw89|rtl_nic|brcm/(?!.*\.hcd)|cypress/(?!.*\.hcd)|ath9k_htc|ar\w+|carl9170|htc_|ath6k|mediatek/(WIFI|mt7)(?!.*(BT_|mt7986|mt7981|mt7988|mt7996|mt7992))|mt76|ath10k/(QCA6174|QCA9377|QCA988X|QCA9887)|ath11k/(WCN6855|QCA6390|QCA2066)|ath12k/WCN7850|rt2|rt3|rt7)',k): want.add(k)
want={k for k in want if not re.search(r'(raspberrypi|rock|pine|bananapi|sunxi|khadas)',k) and os.path.exists(fw[k])}
tot=0
for k in want:
    d=f'{o}/drv/firmware/{k}'; os.makedirs(os.path.dirname(d),exist_ok=True); b=open(fw[k],'rb').read(); open(d,'wb').write(b); tot+=len(b)
print('firmware files',len(want),tot>>20,'MB before compression')
