// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#pragma once

#include <array>
#include <cheri.hh>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <futex.h>
#include <interrupt.h>
#include <locks.hh>
#include <optional>
#include <platform/concepts/ethernet.hh>
#include <thread.h>

namespace VirtioNet
{
	DECLARE_AND_DEFINE_INTERRUPT_CAPABILITY(ethernetInterruptCapability,
	                                        InterruptName::EthernetInterrupt,
	                                        true,
	                                        true);

	static constexpr size_t   NetHeaderSize = 12U;
	static constexpr size_t   MaxFrameSize  = 1536U;
	static constexpr size_t   BufferSize    = NetHeaderSize + MaxFrameSize;
	static constexpr uint16_t QueueSize     = 8U;

	struct alignas(16) VirtqDesc
	{
		uint64_t addr;
		uint32_t len;
		uint16_t flags;
		uint16_t next;
	};

	struct alignas(2) VirtqAvail
	{
		uint16_t flags;
		uint16_t idx;
		uint16_t ring[8];
		uint16_t usedEvent;
	};

	struct VirtqUsedElem
	{
		uint32_t id;
		uint32_t len;
	};

	struct alignas(4) VirtqUsed
	{
		uint16_t      flags;
		uint16_t      idx;
		VirtqUsedElem ring[8];
		uint16_t      availEvent;
	};

	class Driver
	{
		static constexpr uint32_t RegMagic               = 0x000 / 4;
		static constexpr uint32_t RegVersion             = 0x004 / 4;
		static constexpr uint32_t RegDeviceId            = 0x008 / 4;
		static constexpr uint32_t RegDeviceFeatures      = 0x010 / 4;
		static constexpr uint32_t RegDeviceFeaturesSel   = 0x014 / 4;
		static constexpr uint32_t RegDriverFeatures      = 0x020 / 4;
		static constexpr uint32_t RegDriverFeaturesSel   = 0x024 / 4;
		static constexpr uint32_t RegQueueSel            = 0x030 / 4;
		static constexpr uint32_t RegQueueNumMax         = 0x034 / 4;
		static constexpr uint32_t RegQueueNum            = 0x038 / 4;
		static constexpr uint32_t RegQueueReady          = 0x044 / 4;
		static constexpr uint32_t RegQueueNotify         = 0x050 / 4;
		static constexpr uint32_t RegInterruptStatus     = 0x060 / 4;
		static constexpr uint32_t RegInterruptAck        = 0x064 / 4;
		static constexpr uint32_t RegStatus              = 0x070 / 4;
		static constexpr uint32_t RegQueueDescLow        = 0x080 / 4;
		static constexpr uint32_t RegQueueDescHigh       = 0x084 / 4;
		static constexpr uint32_t RegQueueDriverLow      = 0x090 / 4;
		static constexpr uint32_t RegQueueDriverHigh     = 0x094 / 4;
		static constexpr uint32_t RegQueueDeviceLow      = 0x0a0 / 4;
		static constexpr uint32_t RegQueueDeviceHigh     = 0x0a4 / 4;
		static constexpr uint32_t RegConfigBase          = 0x100 / 4;

		static constexpr uint32_t MagicValue             = 0x74726976U;
		static constexpr uint32_t DeviceIdNet            = 1U;
		static constexpr uint32_t StatusAcknowledge      = 1U;
		static constexpr uint32_t StatusDriver           = 2U;
		static constexpr uint32_t StatusDriverOk         = 4U;
		static constexpr uint32_t StatusFeaturesOk       = 8U;
		static constexpr uint16_t DescFlagWrite          = 2U;

		const volatile uint32_t *receiveInterruptFutex = nullptr;
		bool                     present               = false;
		uint16_t                 lastRxUsed            = 0;
		uint16_t                 lastTxUsed            = 0;
		uint16_t                 nextTxSlot            = 0;
		std::array<uint8_t, 6>   mac                   = mac_address_default();

		VirtqDesc  rxDesc[8];
		VirtqAvail rxAvail;
		VirtqUsed  rxUsed;
		uint8_t    rxBufs[8][1548];
		uint8_t    rxDelivered[1536];

		VirtqDesc  txDesc[8];
		VirtqAvail txAvail;
		VirtqUsed  txUsed;
		uint8_t    txBufs[8][1548];

		static volatile uint32_t *mmio()
		{
			return MMIO_CAPABILITY(uint32_t, ethernet);
		}

		static uint64_t phys_addr(const void *ptr)
		{
			return static_cast<uint64_t>(CHERI::Capability{ptr}.address());
		}

		static void fence()
		{
			__atomic_thread_fence(__ATOMIC_SEQ_CST);
		}

		static void setup_queue(volatile uint32_t *regs,
		                        uint32_t           queueIndex,
		                        const VirtqDesc   *desc,
		                        const VirtqAvail  *avail,
		                        const VirtqUsed   *used)
		{
			regs[RegQueueSel] = queueIndex;
			if (regs[RegQueueNumMax] < QueueSize)
			{
				return;
			}
			regs[RegQueueNum] = QueueSize;
			uint64_t descAddr = phys_addr(desc);
			uint64_t availAddr = phys_addr(avail);
			uint64_t usedAddr = phys_addr(used);
			regs[RegQueueDescLow]    = static_cast<uint32_t>(descAddr);
			regs[RegQueueDescHigh]   = static_cast<uint32_t>(descAddr >> 32);
			regs[RegQueueDriverLow]  = static_cast<uint32_t>(availAddr);
			regs[RegQueueDriverHigh] = static_cast<uint32_t>(availAddr >> 32);
			regs[RegQueueDeviceLow]  = static_cast<uint32_t>(usedAddr);
			regs[RegQueueDeviceHigh] = static_cast<uint32_t>(usedAddr >> 32);
			fence();
			regs[RegQueueReady] = 1U;
		}

		void acknowledge_device_irq()
		{
			if (!present)
			{
				return;
			}
			volatile uint32_t *regs = mmio();
			uint32_t           isr  = regs[RegInterruptStatus];
			if (isr != 0U)
			{
				regs[RegInterruptAck] = isr;
			}
		}

		public:
		struct Frame
		{
			uint16_t       length;
			const uint8_t *buffer;
		};

		Driver()
		{
			memset(&rxAvail, 0, sizeof(rxAvail));
			memset(&rxUsed, 0, sizeof(rxUsed));
			memset(&txAvail, 0, sizeof(txAvail));
			memset(&txUsed, 0, sizeof(txUsed));
			receiveInterruptFutex = interrupt_futex_get(
			  STATIC_SEALED_VALUE(ethernetInterruptCapability));
			volatile uint32_t *regs = mmio();
			if (regs[RegMagic] != MagicValue ||
			    regs[RegDeviceId] != DeviceIdNet)
			{
				present = false;
				return;
			}
			// Reset and negotiate VirtIO 1.0 + MAC feature.
			regs[RegStatus] = 0U;
			regs[RegStatus] = StatusAcknowledge | StatusDriver;
			regs[RegDriverFeaturesSel] = 0U;
			regs[RegDriverFeatures]    = 1U << 5;
			regs[RegDriverFeaturesSel] = 1U;
			regs[RegDriverFeatures]    = 1U;
			regs[RegStatus] =
			  StatusAcknowledge | StatusDriver | StatusFeaturesOk;
			if ((regs[RegStatus] & StatusFeaturesOk) == 0U)
			{
				present = false;
				return;
			}

			// Read configured MAC address from device config space.
			uint32_t w0 = regs[RegConfigBase];
			uint32_t w1 = regs[RegConfigBase + 1U];
			mac[0] = static_cast<uint8_t>(w0 & 0xffU);
			mac[1] = static_cast<uint8_t>((w0 >> 8) & 0xffU);
			mac[2] = static_cast<uint8_t>((w0 >> 16) & 0xffU);
			mac[3] = static_cast<uint8_t>((w0 >> 24) & 0xffU);
			mac[4] = static_cast<uint8_t>(w1 & 0xffU);
			mac[5] = static_cast<uint8_t>((w1 >> 8) & 0xffU);

			setup_queue(regs, 0U, rxDesc, &rxAvail, &rxUsed);
			setup_queue(regs, 1U, txDesc, &txAvail, &txUsed);

			for (uint16_t i = 0; i < QueueSize; i++)
			{
				rxDesc[i].addr  = phys_addr(rxBufs[i]);
				rxDesc[i].len   = BufferSize;
				rxDesc[i].flags = DescFlagWrite;
				rxDesc[i].next  = 0U;
				rxAvail.ring[i] = i;
			}
			fence();
			rxAvail.idx = QueueSize;
			regs[RegStatus] = StatusAcknowledge | StatusDriver |
			                  StatusFeaturesOk | StatusDriverOk;
			fence();
			regs[RegQueueNotify] = 0U;
			present              = true;
		}

		static constexpr std::array<uint8_t, 6> mac_address_default()
		{
			return {0x52, 0x54, 0x00, 0x12, 0x34, 0x56};
		}

		static constexpr bool has_unique_mac_address()
		{
			return true;
		}

		void mac_address_set(std::array<uint8_t, 6> address)
		{
			mac = address;
		}

		void mac_address_set()
		{
			mac = mac_address_default();
		}

		bool phy_link_status()
		{
			return true;
		}

		std::optional<Frame> receive_frame()
		{
			if (!present)
			{
				return std::nullopt;
			}
			acknowledge_device_irq();
			fence();
			volatile uint16_t *usedIdx = &rxUsed.idx;
			if (*usedIdx == lastRxUsed)
			{
				return std::nullopt;
			}
			uint16_t      slot    = lastRxUsed % QueueSize;
			uint16_t      descIdx = static_cast<uint16_t>(rxUsed.ring[slot].id);
			uint32_t      total   = rxUsed.ring[slot].len;
			lastRxUsed            = static_cast<uint16_t>(lastRxUsed + 1U);

			uint16_t frameLen = 0U;
			if (descIdx < QueueSize && total > NetHeaderSize)
			{
				uint32_t payload = total - NetHeaderSize;
				if (payload > MaxFrameSize)
				{
					payload = MaxFrameSize;
				}
				frameLen = static_cast<uint16_t>(payload);
				memcpy(rxDelivered, rxBufs[descIdx] + NetHeaderSize, frameLen);
			}

			// Immediately re-post the RX descriptor.
			if (descIdx < QueueSize)
			{
				rxDesc[descIdx].addr  = phys_addr(rxBufs[descIdx]);
				rxDesc[descIdx].len   = BufferSize;
				rxDesc[descIdx].flags = DescFlagWrite;
				rxDesc[descIdx].next  = 0U;
				rxAvail.ring[rxAvail.idx % QueueSize] = descIdx;
				fence();
				rxAvail.idx = static_cast<uint16_t>(rxAvail.idx + 1U);
				fence();
				mmio()[RegQueueNotify] = 0U;
			}

			if (frameLen == 0U)
			{
				return std::nullopt;
			}

			CHERI::Capability<const uint8_t> cap{rxDelivered};
			cap.bounds() = frameLen;
			return Frame{frameLen, cap};
		}

		template<typename Check>
		bool send_frame(const uint8_t *buffer, uint16_t length, Check check)
		{
			if (!present || buffer == nullptr || length == 0U ||
			    length > MaxFrameSize)
			{
				return false;
			}
			uint16_t slot = nextTxSlot;
			nextTxSlot    = static_cast<uint16_t>((nextTxSlot + 1U) % QueueSize);

			uint8_t *dst = txBufs[slot];
			memset(dst, 0, NetHeaderSize);
			memcpy(dst + NetHeaderSize, buffer, length);

			if (!check(dst + NetHeaderSize, length))
			{
				return false;
			}

			txDesc[slot].addr  = phys_addr(dst);
			txDesc[slot].len   = static_cast<uint32_t>(NetHeaderSize + length);
			txDesc[slot].flags = 0U;
			txDesc[slot].next  = 0U;
			txAvail.ring[txAvail.idx % QueueSize] = slot;
			fence();
			txAvail.idx = static_cast<uint16_t>(txAvail.idx + 1U);
			fence();
			mmio()[RegQueueNotify] = 1U;
			fence();
			lastTxUsed = txUsed.idx;
			return true;
		}

		uint32_t receive_interrupt_value()
		{
			return *receiveInterruptFutex;
		}

		int receive_interrupt_complete(Timeout *timeout,
		                               uint32_t lastInterruptValue)
		{
			acknowledge_device_irq();
			fence();
			volatile uint16_t *usedIdx = &rxUsed.idx;
			if (present && *usedIdx != lastRxUsed)
			{
				return 0;
			}
			interrupt_complete(
			  STATIC_SEALED_VALUE(ethernetInterruptCapability));
			if (*receiveInterruptFutex == lastInterruptValue)
			{
				return futex_timed_wait(
				  timeout, receiveInterruptFutex, lastInterruptValue);
			}
			return 0;
		}
	};
} // namespace VirtioNet

using EthernetDevice = VirtioNet::Driver;
static_assert(EthernetAdaptor<EthernetDevice>);
