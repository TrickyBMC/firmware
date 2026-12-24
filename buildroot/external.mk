################################################################################
# TrickyBMC BR2 external packages + kernel hooks.
################################################################################

# Our Rust tools (bmc-identify, package installer) land here in Task 7.
include $(sort $(wildcard $(BR2_EXTERNAL_TRICKYBMC_PATH)/package/*/*.mk))

# Kernel 6.x moved ARM .dts into per-vendor subdirs (arch/arm/boot/dts/aspeed/),
# and our DTS #includes aspeed-g4.dtsi which only resolves from inside that
# subdir. Buildroot's CUSTOM_DTS_PATH copies to the old flat dir, so instead we
# place the DTS into aspeed/ and register it in that subdir's Makefile (as the
# boot-spike did), then build it via BR2_LINUX_KERNEL_INTREE_DTS_NAME
# = "aspeed/aspeed-ast2300-z9ped16". Idempotent for incremental rebuilds.
define TRICKYBMC_INSTALL_DTS
	cp $(BR2_EXTERNAL_TRICKYBMC_PATH)/board/trickybmc/aspeed-ast2300-z9ped16.dts \
	   $(LINUX_DIR)/arch/arm/boot/dts/aspeed/
	grep -q 'aspeed-ast2300-z9ped16.dtb' $(LINUX_DIR)/arch/arm/boot/dts/aspeed/Makefile || \
	  echo 'dtb-$$(CONFIG_ARCH_ASPEED) += aspeed-ast2300-z9ped16.dtb' \
	    >> $(LINUX_DIR)/arch/arm/boot/dts/aspeed/Makefile
endef
LINUX_PRE_BUILD_HOOKS += TRICKYBMC_INSTALL_DTS
