//! The SVS filter and command tables as `svs filters` and `svs commands` print them (names,
//! descriptions and parameters of Soar 9.6.6's `filter_table` and `command_table`, sorted by
//! name as their `std::map`s are).

pub type Entry = (&'static str, &'static str, &'static [(&'static str, &'static str)]);

pub const FILTERS: &[Entry] = &[
    ("all_nodes", "Outputs all nodes in the scene", &[]),
    ("axis_distance", "Output distance between a and b on given axis", &[("a", "Sgnode a"), ("axis", "Axis to measure distance on (xyz)"), ("b", "Sgnode b"), ("reference", "[Optional] - base axis on coord frame of sgnode")]),
    ("axis_distance_select", "Select b if min <= dist(a, b, axis) <= max", &[("a", "Sgnode a"), ("axis", "Axis to measure distance on (xyz)"), ("b", "Sgnode b"), ("max", "maximum distance to select"), ("min", "minimum distance to select"), ("reference", "[Optional] - base axis on coord frame of sgnode")]),
    ("axis_relation_select", "Selects node b if the specified relation holds between a and b", &[("a", "Sgnode a"), ("aligned", "bool - whether the relation holds when the nodes are aligned"), ("axis", "<< x y z >> - axis to test on"), ("b", "Sgnode b"), ("base", "<< a b >> - whether the relation is b relative to a, or vice-versa"), ("bottom", "Smallest distance allowed in ranges"), ("greater", "bool - whether the relation holds when the axis_distance is positive"), ("less", "bool - whether the relation holds when the axis_distnace is negative"), ("top", "Greatest distance allowed in ranges")]),
    ("calculate_placement", "Outputs a position for node a that satisfies the axis separation constraints relative to node b", &[("a", "The node being placed"), ("b", "The node acting as a reference to place node a"), ("x_axis_separation", "Desired separation between a and b along the x axis (default is 0)"), ("y_axis_separation", "Desired separation between a and b along the y axis (default is 0)"), ("z_axis_separation", "Desired separation between a and b along the z axis (default is 0)")]),
    ("closest", "Output node b closest to node a", &[("a", "Sgnode a"), ("b", "Sgnode b"), ("distance_type", "Either centroid or hull")]),
    ("combine_nodes", "Combines nodes in all input sets into a single output set", &[("a", "Can be multiple input sets of nodes to combine")]),
    ("contain", "Returns true if bbox(a) contains bbox(b)", &[("a", "Sgnode a"), ("b", "Sgnode b")]),
    ("contain_select", "Output b if bbox(a) contains bbox(b)", &[("a", "Sgnode a"), ("b", "Sgnode b")]),
    ("distance", "Returns distance between a and b", &[("a", "Sgnode a"), ("b", "Sgnode b"), ("distance_type", "Either centroid or hull")]),
    ("distance_select", "Selects b if min <= dist(a, b) <= max", &[("a", "Sgnode a"), ("b", "Sgnode b"), ("distance_type", "Either centroid or hull"), ("max", "maximum distance to select"), ("min", "minimum distance to select")]),
    ("farthest", "Output node b farthest from node a", &[("a", "Sgnode a"), ("b", "Sgnode b"), ("distance_type", "Either centroid or hull")]),
    ("intersect", "Returns true if a intersects b", &[("a", "Sgnode a"), ("b", "Sgnode b"), ("intersect_type", "Either bbox or hull")]),
    ("intersect_select", "Selects b if a intersects b", &[("a", "Sgnode a"), ("b", "Sgnode b"), ("intersect_type", "Either bbox or hull")]),
    ("larger", "Returns true if volume(a) > volume(b)", &[("a", "Sgnode a"), ("b", "Sgnode b"), ("volume_type", "Either bbox or scale")]),
    ("larger_select", "Select b if volume(a) > volume(b)", &[("a", "Sgnode a"), ("b", "Sgnode b"), ("volume_type", "Either bbox or scale")]),
    ("largest", "Select node a with the largest volume", &[("a", "Sgnode a"), ("volume_type", "Either bbox or scale")]),
    ("monitor_position", "monitor the position of a node over time", &[("a", "The node whose position you want to monitor")]),
    ("monitor_volume", "monitor the volume of a node over time", &[("a", "The node whose volume you want to monitor")]),
    ("node", "Ouputs the node with the given id", &[("id", "Id of the node to output")]),
    ("node_bbox", "Outputs the bounding box of each node a", &[("a", "Sgnode a")]),
    ("node_position", "Outputs the position of each node a", &[("a", "Sgnode a")]),
    ("node_rotation", "Outputs the rotation of each node a", &[("a", "Sgnode a")]),
    ("node_scale", "Outputs the scale of each node a", &[("a", "Sgnode a")]),
    ("occlusion", "Returns rough percentage of a occluded by nodes in set b from viewpoint of eye", &[("a", "Node to check the occlusion for"), ("b", "Set of nodes to check as occluders"), ("eye", "Node to act as the viewpoint to check for occlusion from")]),
    ("overlap", "Returns the percentage of a overlapped by b", &[("a", "Sgnode a"), ("b", "Sgnode b")]),
    ("overlap_select", "Selects b if min <= overlap(a, b) <= max", &[("a", "Sgnode a"), ("b", "Sgnode b"), ("max", "maximum overlap to select"), ("min", "minimum overlap to select")]),
    ("remove_node", "Removes the node given by id from the node set a", &[("a", "A set of nodes"), ("id", "Id of the node to be removed from the input set a")]),
    ("smaller", "Returns true if volume(a) < volume(b)", &[("a", "Sgnode a"), ("b", "Sgnode b"), ("volume_type", "Either bbox or scale")]),
    ("smaller_select", "Select b if volume(a) < volume(b)", &[("a", "Sgnode a"), ("b", "Sgnode b"), ("volume_type", "Either bbox or scale")]),
    ("smallest", "Select node a with the smallest volume", &[("a", "Sgnode a"), ("volume_type", "Either bbox or scale")]),
    ("tag_select", "Outputs all nodes in a which have the given tag", &[("a", "Sgnode a"), ("tag_name", "Name of the tag to select"), ("tag_value", "Value of the tag to select")]),
    ("volume", "Returns volume of each node a", &[("a", "Sgnode a"), ("volume_type", "Either bbox or scale")]),
    ("volume_select", "Select a if min <= volume(a) <= max", &[("a", "Sgnode a"), ("max", "maximum volume to select"), ("min", "minimum volume to select"), ("volume_type", "Either bbox or scale")]),
];

pub const COMMANDS: &[Entry] = &[
    ("add_node", "Create a new node and adds it to the scene", &[("geometry", "Either box, point, sphere, or group"), ("id", "Id of the new node"), ("parent", "Id of the parent node to attach to"), ("position", "[Optional] - node position {^x ^y ^z}"), ("rotation", "[Optional] - node rotation {^x ^y ^z}"), ("scale", "[Optional] - node scale {^x ^y ^z}"), ("tags", "[Optional] - any att/val pairs underneath added as tags")]),
    ("copy_node", "Creates a copy of the given source node", &[("copy_tags", "[Optional] - true/false to copy tags from source node"), ("id", "Id of the new node"), ("parent", "[Optional] - Id of the parent node to attach to"), ("position", "[Optional] - node position {^x ^y ^z}"), ("rotation", "[Optional] - node rotation {^x ^y ^z}"), ("scale", "[Optional] - node scale {^x ^y ^z}"), ("source", "Id of the node to copy from"), ("tags", "[Optional] - any att/val pairs underneath added as tags")]),
    ("copy_transform", "Sets transforms on the destination node to those on the source", &[("destination", "Id of the node to copy the transforms to"), ("position", "[Optional] - yes/no to copy position transform"), ("rotation", "[Optional] - yes/no to copy rotation transform"), ("scale", "[Optional] - yes/no to copy scale transform"), ("source", "Id of the node to copy the transforms from")]),
    ("delete_node", "Deletes the node from the scene", &[("id", "Id of the node to delete")]),
    ("delete_tag", "Deletes a tag from a node", &[("id", "Id of the node"), ("tag_name", "Name of the tag to delete")]),
    ("extract", "Continually extracts a filter", &[("other", "See specific filter for other parameters"), ("type", "Type of the filter to extract")]),
    ("extract_once", "Extracts a filter once", &[("other", "See specific filter for other parameters"), ("type", "Type of the filter to extract")]),
    ("set_tag", "Sets a tag on a given node (replaces existing)", &[("id", "Id of the node to tag"), ("tag_name", "Name of the tag to set"), ("tag_value", "Value of the tag to set")]),
    ("set_transform", "Sets the transforms for a given node", &[("id", "Id of the node to change"), ("position", "[Optional] - node position {^x ^y ^z}"), ("rotation", "[Optional] - node rotation {^x ^y ^z}"), ("scale", "[Optional] - node scale {^x ^y ^z}")]),
];
