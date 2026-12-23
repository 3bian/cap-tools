// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#pragma once

#include <cheri.hh>
#include <compartment-macros.h>
#include <optional>
#include <stdint.h>
#include <utils.hh>

template<size_t MaxIntrID, typename SourceID, typename Priority>
class StandardPlic : private utils::NoCopyNoMove
{
	public:
	StandardPlic()
	{
		volatile uint32_t *range    = MMIO_CAPABILITY(uint32_t, plic);
		size_t             nSources = (MaxIntrID + 32U) & ~0x1fU;
		size_t             nGroups  = nSources >> 5;

		auto setField = [&](auto &field, size_t offset, size_t size) {
			CHERI::Capability capability{range};
			capability.address() += offset;
			capability.bounds() = size;
			field               = capability;
		};
		setField(plicPrios, PriorityOffset, nSources * sizeof(uint32_t));
		setField(plicPendings, PendingOffset, nSources / 8);
		setField(plicEnables, EnableOffset, nSources / 8);
		setField(plicThres, ThresholdOffset, sizeof(uint32_t));
		setField(plicClaim, ClaimOffset, sizeof(uint32_t));

		for (size_t i = 0; i < nGroups; i++)
		{
			plicEnables[i] = 0U;
		}
		for (size_t i = 1; i <= MaxIntrID; i++)
		{
			plicPrios[i] = 0U;
		}
		*plicThres = 0U;
	}

	void interrupt_enable(SourceID src)
	{
		size_t   idx    = src >> 5;
		size_t   bitPos = src & 0x1f;
		uint32_t value  = plicEnables[idx] | (1U << bitPos);
		plicEnables[idx] = value;
	}

	void interrupt_disable(SourceID src)
	{
		size_t   idx    = src >> 5;
		size_t   bitPos = src & 0x1f;
		uint32_t value  = plicEnables[idx] & ~(1U << bitPos);
		plicEnables[idx] = value;
	}

	void priority_set(SourceID src, Priority prio)
	{
		plicPrios[src] = prio;
	}

	std::optional<SourceID> interrupt_claim()
	{
		uint32_t claim = *plicClaim;
		if (claim == 0U)
		{
			return std::nullopt;
		}
		return std::optional<SourceID>{static_cast<SourceID>(claim)};
	}

	void interrupt_complete(SourceID src)
	{
		*plicClaim = src;
	}

	private:
	static constexpr size_t PriorityOffset  = 0x0U;
	static constexpr size_t PendingOffset   = 0x1000U;
	static constexpr size_t EnableOffset    = 0x2000U;
	static constexpr size_t ThresholdOffset = 0x200000U;
	static constexpr size_t ClaimOffset     = 0x200004U;

	volatile uint32_t *plicPrios;
	volatile uint32_t *plicPendings;
	volatile uint32_t *plicEnables;
	volatile uint32_t *plicThres;
	volatile uint32_t *plicClaim;
};

template<size_t MaxIntrID, typename SourceID, typename Priority>
using Plic = StandardPlic<MaxIntrID, SourceID, Priority>;
