// Copyright (C) 2026 Joshua C
//
// Guest test (Darling, iokitd running; also runs on macOS): the IOParentMatch key of a matching dictionary.
//
// IOParentMatch holds a second matching dictionary. A service matches only if one of its providers matches that
// dictionary: its direct provider or any provider above it in the IOService plane. Apple's own IOKitUser uses the
// key this way (IOAVLib looks for services below a registry path), and libusb uses it to find the interfaces of
// one USB device. The test checks, against the registry as IOKit's public calls show it:
//   - a value that is not a dictionary is ignored, so the services found are the same as without the key;
//   - a parent dictionary that no service matches finds nothing;
//   - a service is not its own parent;
//   - for every service and every service above it (found with IORegistryEntryGetParentIterator), matching by
//     the upper service's registry ID finds the lower one, and everything it finds lies below the upper one;
//   - a parent dictionary that has an IOParentMatch of its own walks on from that parent.
// The last two need a service that has another service above it. A registry without one (iokitd publishes its
// services directly under the root today) prints a NOTE and checks only the first three.
// Installed baseline: the first check fails (any dictionary with IOParentMatch finds nothing). Candidate: PASS.
// Prints PASS or the first FAIL; exit status 0 on PASS.
#include <CoreFoundation/CoreFoundation.h>
#include <IOKit/IOKitLib.h>
#include <stdio.h>

static int failures;
#define CHECK(c, ...) do { if (!(c)) { printf("FAIL line %d: ", __LINE__); printf(__VA_ARGS__); printf("\n"); failures++; } } while (0)

#define kMaxServices 512
#define kMaxAncestors 32

static uint64_t entryID(io_registry_entry_t entry)
{
	uint64_t id = 0;
	IORegistryEntryGetRegistryEntryID(entry, &id);
	return id;
}

// The registry IDs of the services a matching dictionary finds. Consumes the dictionary.
static int matchingIDs(CFMutableDictionaryRef matching, uint64_t* ids, int max)
{
	io_iterator_t it;
	if (IOServiceGetMatchingServices(kIOMasterPortDefault, matching, &it) != KERN_SUCCESS)
		return -1;
	int count = 0;
	io_service_t service;
	while ((service = IOIteratorNext(it)) != IO_OBJECT_NULL)
	{
		if (count < max)
			ids[count++] = entryID(service);
		IOObjectRelease(service);
	}
	IOObjectRelease(it);
	return count;
}

static int contains(const uint64_t* ids, int count, uint64_t id)
{
	for (int i = 0; i < count; i++)
	{
		if (ids[i] == id)
			return 1;
	}
	return 0;
}

// The registry IDs of the services above an entry in the IOService plane, through every parent.
static void addAncestors(io_registry_entry_t entry, uint64_t* ids, int* count)
{
	io_iterator_t parents;
	if (IORegistryEntryGetParentIterator(entry, kIOServicePlane, &parents) != KERN_SUCCESS)
		return;
	io_registry_entry_t parent;
	while ((parent = IOIteratorNext(parents)) != IO_OBJECT_NULL)
	{
		uint64_t id = entryID(parent);
		if (IOObjectConformsTo(parent, "IOService") && !contains(ids, *count, id) && *count < kMaxAncestors)
			ids[(*count)++] = id;
		addAncestors(parent, ids, count);
		IOObjectRelease(parent);
	}
	IOObjectRelease(parents);
}

static CFMutableDictionaryRef serviceWithParent(CFTypeRef parentMatch)
{
	CFMutableDictionaryRef matching = IOServiceMatching("IOService");
	CFDictionarySetValue(matching, CFSTR(kIOParentMatchKey), parentMatch);
	return matching;
}

static int sameSet(const uint64_t* a, int na, const uint64_t* b, int nb)
{
	if (na != nb)
		return 0;
	for (int i = 0; i < na; i++)
	{
		if (!contains(b, nb, a[i]))
			return 0;
	}
	return 1;
}

int main(void)
{
	static uint64_t all[kMaxServices], found[kMaxServices];
	int allCount = matchingIDs(IOServiceMatching("IOService"), all, kMaxServices);
	CHECK(allCount > 0, "IOServiceMatching(\"IOService\") found no services");
	if (allCount <= 0)
		return 1;

	// A value that is not a dictionary is ignored
	int count = matchingIDs(serviceWithParent(CFSTR("not a dictionary")), found, kMaxServices);
	CHECK(sameSet(all, allCount, found, count), "IOParentMatch with a string value found %d services, without the key %d",
		count, allCount);

	// A parent dictionary no service matches: an ID with the top bit set, which no registry entry has
	CFMutableDictionaryRef nobody = IORegistryEntryIDMatching(1ull << 63 | 1);
	count = matchingIDs(serviceWithParent(nobody), found, kMaxServices);
	CFRelease(nobody);
	CHECK(count == 0, "a parent dictionary that matches no service found %d services", count);

	unsigned pairs = 0, nested = 0;
	for (int i = 0; i < allCount; i++)
	{
		CFMutableDictionaryRef self = IORegistryEntryIDMatching(all[i]);
		io_service_t service = IOServiceGetMatchingService(kIOMasterPortDefault, self);
		if (service == IO_OBJECT_NULL)
			continue; // gone since the list was made

		// A service is not its own parent
		CFMutableDictionaryRef selfAsParent = IORegistryEntryIDMatching(all[i]);
		count = matchingIDs(serviceWithParent(selfAsParent), found, kMaxServices);
		CFRelease(selfAsParent);
		CHECK(!contains(found, count, all[i]), "service %llu matched itself as its parent", all[i]);

		uint64_t ancestors[kMaxAncestors];
		int ancestorCount = 0;
		addAncestors(service, ancestors, &ancestorCount);

		for (int a = 0; a < ancestorCount; a++)
		{
			pairs++;
			CFMutableDictionaryRef parent = IORegistryEntryIDMatching(ancestors[a]);
			count = matchingIDs(serviceWithParent(parent), found, kMaxServices);
			CFRelease(parent);
			CHECK(contains(found, count, all[i]), "service %llu not found below service %llu", all[i], ancestors[a]);

			// Everything found lies below the parent
			for (int f = 0; f < count; f++)
			{
				CFMutableDictionaryRef lookUp = IORegistryEntryIDMatching(found[f]);
				io_service_t other = IOServiceGetMatchingService(kIOMasterPortDefault, lookUp);
				if (other == IO_OBJECT_NULL)
					continue;
				uint64_t above[kMaxAncestors];
				int aboveCount = 0;
				addAncestors(other, above, &aboveCount);
				CHECK(contains(above, aboveCount, ancestors[a]), "service %llu matched parent %llu, which is not above it",
					found[f], ancestors[a]);
				IOObjectRelease(other);
			}

			// A parent dictionary with a parent match of its own: some service above ancestors[a]
			for (int b = 0; b < ancestorCount; b++)
			{
				if (b == a)
					continue;
				CFMutableDictionaryRef middle = IORegistryEntryIDMatching(ancestors[a]);
				CFMutableDictionaryRef top = IORegistryEntryIDMatching(ancestors[b]);
				CFDictionarySetValue(middle, CFSTR(kIOParentMatchKey), top);
				CFRelease(top);

				// Is ancestors[b] above ancestors[a]?
				CFMutableDictionaryRef lookUp = IORegistryEntryIDMatching(ancestors[a]);
				io_service_t middleService = IOServiceGetMatchingService(kIOMasterPortDefault, lookUp);
				uint64_t aboveMiddle[kMaxAncestors];
				int aboveMiddleCount = 0;
				if (middleService != IO_OBJECT_NULL)
				{
					addAncestors(middleService, aboveMiddle, &aboveMiddleCount);
					IOObjectRelease(middleService);
				}
				int expected = contains(aboveMiddle, aboveMiddleCount, ancestors[b]);

				count = matchingIDs(serviceWithParent(middle), found, kMaxServices);
				CFRelease(middle);
				CHECK(contains(found, count, all[i]) == expected,
					"service %llu, parent %llu with parent %llu: found %d, expected %d",
					all[i], ancestors[a], ancestors[b], !expected, expected);
				nested += expected;
			}
		}
		IOObjectRelease(service);
	}

	if (pairs == 0)
		printf("NOTE: no service has another service above it; only the first three checks ran\n");
	else
		printf("checked %u service/parent pairs, %u nested\n", pairs, nested);

	if (failures == 0)
		printf("PASS\n");
	return failures != 0;
}
